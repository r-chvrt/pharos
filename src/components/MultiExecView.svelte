<script lang="ts">
  import { notify } from "../lib/toasts";
  import type { CommandAlias, SshServerConfig } from "../lib/types";
  import type { TabState } from "../lib/ssh";
  import { isPreview } from "../lib/docker";
  import { getConfig, onConfigEvent, saveCommandAliases } from "../lib/backend";
  import { aliasErrorMessage, aliasForCommand, appendAlias, exampleCommands, filterAliases, MAX_ALIASES, removeAlias, updateAlias } from "../lib/aliases";
  import ServerTargetSelector from "./ServerTargetSelector.svelte";
  import MultiExecResults from "./MultiExecResults.svelte";
  import MultiExecHistory from "./MultiExecHistory.svelte";
  import { t, tn } from "../lib/locale";
  import Icon from "./Icon.svelte";
  import {
    commandProblem,
    connectBlocker,
    CONCURRENCY,
    DEFAULT_TIMEOUT,
    readLoadShellConfig,
    retryPlan,
    writeLoadShellConfig,
    MAX_COMMAND_LEN,
    MAX_TARGETS,
    multiExecApi,
    multiExecErrorMessage,
    selectableServers,
    TIMEOUT_OPTIONS,
    type ServerOutcome,
  } from "../lib/multi-exec";

  interface Props {
    servers: SshServerConfig[];
    /** Terminal status per server id: an open terminal lends its connection. */
    tabStatus: Record<string, TabState["status"]>;
    /** Saved command aliases (loaded from config when omitted). */
    aliases?: CommandAlias[];
    /** Setting: root servers meeting the root policy may receive the command. */
    allowRoot?: boolean;
    onclose: () => void;
  }

  let { servers, tabStatus, aliases: aliasesProp, allowRoot = false, onclose }: Props = $props();

  let loadedAliases = $state<CommandAlias[]>([]);
  let libraryQuery = $state("");
  let commandInput = $state<HTMLInputElement | null>(null);

  $effect(() => {
    if (aliasesProp !== undefined) return;
    let stop: (() => void) | undefined;
    void (async () => {
      try {
        loadedAliases = (await getConfig()).commandAliases;
      } catch {
        // Keep empty list when config cannot be read.
      }
      stop = await onConfigEvent((next) => {
        loadedAliases = next.commandAliases;
      });
    })();
    return () => stop?.();
  });

  const savedAliases = $derived(aliasesProp ?? loadedAliases);
  const visibleSaved = $derived(filterAliases(savedAliases, libraryQuery));
  const visibleExamples = $derived(filterAliases(exampleCommands(), libraryQuery));

  function fillCommand(cmd: string) {
    command = cmd;
    confirming = false;
    error = null;
    commandInput?.focus();
  }

  let selected = $state<string[]>([]);
  let command = $state("");
  let timeoutSec = $state<number>(DEFAULT_TIMEOUT);
  let loadShellConfig = $state(readLoadShellConfig());
  let confirming = $state(false);
  let running = $state(false);
  let error = $state<string | null>(null);
  let results = $state<{ command: string; outcomes: ServerOutcome[]; loadShellConfig: boolean; sudo: boolean } | null>(null);
  let historyView = $state<MultiExecHistory | null>(null);
  let view = $state<"run" | "history">("run");
  let infoOpen = $state(false);
  function reuseFromHistory(cmd: string) {
    view = "run";
    fillCommand(cmd);
  }
  let trigger: HTMLElement | null = null;
  let confirmation = $state<HTMLDialogElement | null>(null);
  let cancelButton = $state<HTMLButtonElement | null>(null);
  // sudo: one server only, offered after a read-only `id -nG` check; the password
  // lives in this field until the send, then is cleared whatever the outcome.
  let useSudo = $state(false);
  let password = $state("");
  let sudoCheck = $state<{ serverId: string; available: boolean | null } | null>(null);

  // "My commands" managed from the group command view: create from the typed
  // command, edit, delete, or copy a built-in example. Same store as the Commands tab.
  let aliasForm = $state<{ mode: "create" } | { mode: "edit"; id: string } | null>(null);
  let aliasLabel = $state("");
  let aliasCommand = $state("");
  let savingAlias = $state(false);
  let aliasLabelInput = $state<HTMLInputElement | null>(null);
  let deleteTarget = $state<CommandAlias | null>(null);
  const aliasFormOpen = $derived(aliasForm !== null);
  const existingAlias = $derived(aliasForCommand(savedAliases, command));
  const aliasesFull = $derived(savedAliases.length >= MAX_ALIASES);

  function openAliasForm() {
    deleteTarget = null;
    aliasLabel = "";
    aliasCommand = command;
    aliasForm = { mode: "create" };
    queueMicrotask(() => aliasLabelInput?.focus());
  }

  function openEditForm(item: CommandAlias) {
    deleteTarget = null;
    aliasLabel = item.label;
    aliasCommand = item.command;
    aliasForm = { mode: "edit", id: item.id };
    queueMicrotask(() => aliasLabelInput?.focus());
  }

  function closeAliasForm() {
    aliasForm = null;
    commandInput?.focus();
  }

  async function persistAliases(next: CommandAlias[], notice: string): Promise<boolean> {
    savingAlias = true;
    try {
      const saved = await saveCommandAliases({ aliases: next });
      if (aliasesProp === undefined) loadedAliases = saved.commandAliases;
      notify("success", notice);
      return true;
    } catch (err) {
      notify("error", aliasErrorMessage(err));
      return false;
    } finally {
      savingAlias = false;
    }
  }

  async function saveAlias(event: SubmitEvent) {
    event.preventDefault();
    if (savingAlias || !aliasForm) return;
    const label = aliasLabel.trim();
    const result =
      aliasForm.mode === "create"
        ? appendAlias(savedAliases, aliasLabel, aliasCommand)
        : updateAlias(savedAliases, aliasForm.id, aliasLabel, aliasCommand);
    if (!result.ok) {
      notify("error", aliasErrorMessage(result.problem));
      aliasLabelInput?.focus();
      return;
    }
    const notice = aliasForm.mode === "create"
      ? t("aliases.savedFromGroup", { label })
      : t("aliases.updatedFromGroup", { label });
    if (await persistAliases(result.aliases, notice)) closeAliasForm();
    else aliasLabelInput?.focus();
  }

  async function addExample(example: CommandAlias) {
    if (savingAlias) return;
    deleteTarget = null;
    const result = appendAlias(savedAliases, example.label, example.command);
    if (!result.ok) {
      notify("error", aliasErrorMessage(result.problem));
      return;
    }
    await persistAliases(result.aliases, t("aliases.savedFromGroup", { label: example.label }));
  }

  async function confirmDelete() {
    if (!deleteTarget || savingAlias) return;
    const target = deleteTarget;
    if (await persistAliases(removeAlias(savedAliases, target.id), t("aliases.deletedFromGroup", { label: target.label }))) {
      deleteTarget = null;
      if (aliasForm?.mode === "edit" && aliasForm.id === target.id) aliasForm = null;
      commandInput?.focus();
    }
  }

  const candidates = $derived(selectableServers(servers, allowRoot));
  const preview = isPreview();
  const connected = (id: string) => tabStatus[id] === "connected";
  // Without a terminal, the backend opens its own connection: it needs a pinned
  // host key and, for password auth, a stored password.
  const blocker = (server: SshServerConfig): string | null =>
    connected(server.id) ? null : connectBlocker(server);
  const targets = $derived(candidates.filter((s) => selected.includes(s.id) && !blocker(s)));
  // What the confirmation showed; a change afterwards cancels it.
  let reviewed = $state("");
  const requestKey = $derived(JSON.stringify([targets.map((s) => s.id), command.trim(), timeoutSec, useSudo, loadShellConfig]));
  $effect(() => {
    if (confirming && requestKey !== reviewed) confirming = false;
  });
  const problem = $derived(commandProblem(command));
  // sudo makes no sense on root: never offered there.
  const sudoServer = $derived(targets.length === 1 && targets[0]!.username !== "root" ? targets[0] : null);
  const sudoOffered = $derived(!!sudoServer && sudoCheck?.serverId === sudoServer.id && sudoCheck.available === true);

  $effect(() => {
    const server = sudoServer;
    if (!server) {
      useSudo = false;
      password = "";
      return;
    }
    if (sudoCheck?.serverId === server.id) return;
    sudoCheck = { serverId: server.id, available: null };
    multiExecApi
      .sudoAvailable(server.id)
      .then((available) => {
        if (sudoCheck?.serverId === server.id) sudoCheck = { serverId: server.id, available };
      })
      .catch(() => {
        if (sudoCheck?.serverId === server.id) sudoCheck = { serverId: server.id, available: false };
      });
  });

  $effect(() => {
    if (!confirming || !confirmation) return;
    const dialog = confirmation;
    dialog.showModal();
    cancelButton?.focus();
    return () => dialog.close();
  });

  // Retry: same command, only the servers that failed and can still receive it,
  // through the usual confirmation. Never offered after a sudo run.
  let retrying = $state(false);
  const sendableIds = $derived(candidates.filter((s) => !blocker(s)).map((s) => s.id));
  const retry = $derived(results && !results.sudo ? retryPlan(results.outcomes, sendableIds) : null);
  const labelOf = (id: string) => servers.find((s) => s.id === id)?.label ?? id;

  function retryFailed(event: MouseEvent) {
    trigger = event.currentTarget as HTMLElement;
    if (!results || !retry || retry.retry.length === 0 || running) return;
    command = results.command;
    loadShellConfig = results.loadShellConfig;
    useSudo = false;
    password = "";
    selected = [...retry.retry];
    error = problem ?? null;
    if (!error && targets.length > MAX_TARGETS) error = t("multiExec.tooManyTargets", { max: MAX_TARGETS });
    retrying = !error;
    reviewed = requestKey;
    confirming = !error;
  }

  function review(event: SubmitEvent) {
    trigger = event.submitter ?? commandInput;
    retrying = false;
    event.preventDefault();
    error = problem ?? (targets.length === 0 ? t("multiExec.chooseServer") : null);
    if (!error && targets.length > MAX_TARGETS) error = t("multiExec.tooManyTargets", { max: MAX_TARGETS });
    if (!error && useSudo && !password) error = t("multiExec.enterSudoPassword");
    reviewed = requestKey;
    confirming = !error;
  }

  function cancelReview() {
    confirmation?.close();
    confirming = false;
    if (trigger?.isConnected) trigger.focus();
    else commandInput?.focus();
  }

  async function send() {
    if (requestKey !== reviewed) {
      confirming = false;
      error = t("multiExec.requestChanged");
      return;
    }
    confirming = false;
    running = true;
    error = null;
    const sent = command.trim();
    const sudoTarget = useSudo && sudoOffered ? sudoServer : null;
    const secret = password;
    password = "";
    try {
      const outcomes = sudoTarget
        ? [await multiExecApi.sudoRun(sudoTarget.id, sent, secret, timeoutSec)]
        : await multiExecApi.run(
            targets.map((s) => s.id),
            sent,
            timeoutSec,
            loadShellConfig,
          );
      results = { command: sudoTarget ? `sudo ${sent}` : sent, outcomes, loadShellConfig: !sudoTarget && loadShellConfig, sudo: !!sudoTarget };
      retrying = false;
      if (!sudoTarget) void historyView?.refresh();
    } catch (err) {
      error = multiExecErrorMessage(err);
    } finally {
      running = false;
    }
  }
</script>

<section class="multi-exec" aria-labelledby="multi-exec-title">
  <header class="toolbar">
    <div class="toolbar-text">
      <div class="title-row">
        <h1 id="multi-exec-title">{t("multiExec.title")}</h1>
        <span class="info" class:open={infoOpen}>
          <button
            type="button"
            class="info-btn"
            aria-label={t("multiExec.infoLabel")}
            aria-describedby="multi-exec-intro"
            aria-expanded={infoOpen}
            onclick={() => (infoOpen = !infoOpen)}
            onkeydown={(e) => e.key === "Escape" && (infoOpen = false)}
          >
            <Icon name="info" size={15} />
          </button>
          <span id="multi-exec-intro" role="tooltip" class="tip">
            {t("multiExec.intro", {
              concurrency: CONCURRENCY,
              rootRule: allowRoot ? t("multiExec.rootAllowedNote") : t("multiExec.rootExcludedNote"),
            })}
            {#if preview} <strong>{t("common.browserPreviewDemo")}</strong>{/if}
          </span>
        </span>
      </div>
    </div>
    <div class="segmented view-tabs" role="tablist">
      <button type="button" role="tab" id="multi-exec-tab-run" aria-selected={view === "run"} class:active={view === "run"} onclick={() => (view = "run")}>
        {t("multiExec.commandLabel")}
      </button>
      <button type="button" role="tab" id="multi-exec-tab-history" aria-selected={view === "history"} class:active={view === "history"} onclick={() => (view = "history")}>
        {t("multiExecHistory.title")}
      </button>
    </div>
    <button type="button" class="btn-secondary" onclick={onclose}>{t("common.backToClient")}</button>
  </header>

  <div class="run-pane" hidden={view !== "run"} role="tabpanel" aria-labelledby="multi-exec-tab-run">
  <form class="request" onsubmit={review}>
    <div class="targets-col"><ServerTargetSelector {servers} {tabStatus} {selected} {allowRoot} disabled={running} onChange={(next) => (selected = next)} /></div>

    <div class="compose-col">
    <fieldset disabled={running} class="command">
      <label for="multi-exec-command" class="command-label">{t("multiExec.commandLabel")}</label>
      <div class="prompt-field">
        <span class="prompt" aria-hidden="true">$</span>
        <input
          id="multi-exec-command"
          class="mono"
          bind:this={commandInput}
          bind:value={command}
          maxlength={MAX_COMMAND_LEN}
          autocomplete="off"
          spellcheck="false"
          placeholder="uptime"
          oninput={() => (confirming = false)}
        />
      </div>
      <div class="options">
        <label class="option-field" for="multi-exec-timeout">
          <span>{t("multiExec.timeoutLabel")}</span>
          <select id="multi-exec-timeout" bind:value={timeoutSec}>
            {#each TIMEOUT_OPTIONS as option (option)}
              <option value={option}>{t("common.seconds", { count: option })}</option>
            {/each}
          </select>
        </label>
        <label class="checkbox-inline shell-config" title={t("multiExec.loadShellConfigHint")}>
          <input
            type="checkbox"
            bind:checked={loadShellConfig}
            disabled={useSudo}
            onchange={() => writeLoadShellConfig(loadShellConfig)}
          />
          {t("multiExec.loadShellConfig")}
        </label>
      </div>
      {#if sudoServer}
        <div class="sudo">
          {#if sudoOffered}
            <label class="checkbox-inline"><input type="checkbox" bind:checked={useSudo} /> {t("multiExec.useSudoOn", { label: sudoServer.label })}</label>
            {#if useSudo}
              <label for="multi-exec-password">
                <span>{t("multiExec.sudoPasswordLabel")}</span>
                <input id="multi-exec-password" type="password" bind:value={password} autocomplete="off" spellcheck="false" />
              </label>
            {/if}
          {:else if sudoCheck?.available === null}
            <span class="meta">{t("multiExec.checkingSudo")}</span>
          {/if}
        </div>
      {/if}
      <div class="command-actions">
        <button type="submit" class="btn-primary send"><Icon name="send" size={15} />{t("multiExec.reviewAndSend")}</button>
        {#if existingAlias}
          <span class="meta">{t("aliases.alreadySaved", { label: existingAlias.label })}</span>
        {:else}
          <button
            type="button"
            class="btn-ghost"
            disabled={!command.trim() || aliasesFull || aliasFormOpen}
            title={aliasesFull ? t("aliases.maxTitle", { max: MAX_ALIASES }) : t("aliases.saveFromGroupTitle")}
            onclick={openAliasForm}
          >{t("aliases.saveFromGroup")}</button>
        {/if}
      </div>
    </fieldset>

    <section class="library" aria-labelledby="multi-exec-library-title">
      <div class="library-head">
        <h2 id="multi-exec-library-title">{t("aliases.libraryTitle")}</h2>
        <p class="meta library-hint">{t("aliases.examplesHint")}</p>
        <span class="search">
          <Icon name="search" size={14} />
          <input
            type="search"
            bind:value={libraryQuery}
            placeholder={t("aliases.filterPlaceholder")}
            aria-label={t("aliases.filterAria")}
            spellcheck="false"
          />
        </span>
      </div>
      {#if visibleSaved.length === 0 && visibleExamples.length === 0}
        <p class="meta">{t("aliases.noLibraryMatch", { query: libraryQuery.trim() })}</p>
      {:else}
        {#if visibleSaved.length > 0}
          <div class="library-group">
            <h3>{t("aliases.myCommands")}</h3>
            <div class="library-list">
              {#each visibleSaved as item (item.id)}
                <span class="library-entry">
                  <button
                    type="button"
                    class="library-item"
                    disabled={running}
                    title={item.command}
                    onclick={() => fillCommand(item.command)}
                  >
                    <span class="library-label">{item.label}</span>
                    <code class="mono">{item.command}</code>
                  </button>
                  <button
                    type="button"
                    class="library-action"
                    disabled={running || savingAlias}
                    aria-label={t("aliases.editAria", { label: item.label })}
                    title={t("common.edit")}
                    onclick={() => openEditForm(item)}
                  ><Icon name="edit" size={13} /></button>
                  <button
                    type="button"
                    class="library-action danger"
                    disabled={running || savingAlias}
                    aria-label={t("aliases.deleteAria", { label: item.label })}
                    title={t("common.delete")}
                    onclick={() => {
                      aliasForm = null;
                      deleteTarget = item;
                    }}
                  ><Icon name="close" size={13} /></button>
                </span>
              {/each}
            </div>
          </div>
        {/if}
        {#if visibleExamples.length > 0}
          <div class="library-group">
            <h3>{t("aliases.examplesTitle")}</h3>
            <div class="library-list">
              {#each visibleExamples as item (item.id)}
                {@const saved = aliasForCommand(savedAliases, item.command)}
                <span class="library-entry">
                  <button
                    type="button"
                    class="library-item"
                    disabled={running}
                    title={item.command}
                    onclick={() => fillCommand(item.command)}
                  >
                    <span class="library-label">{item.label}</span>
                    <code class="mono">{item.command}</code>
                  </button>
                  <button
                    type="button"
                    class="library-action"
                    disabled={running || savingAlias || aliasesFull || saved !== null}
                    aria-label={t("aliases.addToMyCommandsAria", { label: item.label })}
                    title={saved
                      ? t("aliases.alreadySaved", { label: saved.label })
                      : aliasesFull
                        ? t("aliases.maxTitle", { max: MAX_ALIASES })
                        : t("aliases.addToMyCommands")}
                    onclick={() => addExample(item)}
                  ><Icon name="plus" size={13} /></button>
                </span>
              {/each}
            </div>
          </div>
        {/if}
      {/if}
    </section>
    </div>
  </form>

  {#if deleteTarget}
    <div class="alias-save" role="alertdialog" aria-labelledby="multi-exec-alias-delete">
      <h2 id="multi-exec-alias-delete">{t("aliases.deleteTitle", { label: deleteTarget.label })}</h2>
      <p class="meta">{t("aliases.deleteCommandPrefix")} <code class="mono">{deleteTarget.command}</code></p>
      <div class="actions">
        <button type="button" class="btn-primary" disabled={savingAlias} onclick={confirmDelete}>{t("common.delete")}</button>
        <button type="button" class="btn-secondary" disabled={savingAlias} onclick={() => { deleteTarget = null; commandInput?.focus(); }}>{t("common.cancel")}</button>
      </div>
    </div>
  {/if}
  {#if aliasForm}
    <form class="alias-save" onsubmit={saveAlias} aria-labelledby="multi-exec-alias-title">
      <h2 id="multi-exec-alias-title">{aliasForm.mode === "edit" ? t("aliases.editDialogTitle") : t("aliases.newDialogTitle")}</h2>
      <p class="meta">{t("aliases.saveFromGroupHint")}</p>
      <label>
        <span>{t("aliases.labelField")}</span>
        <input bind:this={aliasLabelInput} bind:value={aliasLabel} placeholder={t("aliases.labelPlaceholder")} maxlength="60" autocomplete="off" readonly={savingAlias} />
      </label>
      <label>
        <span>{t("aliases.commandField")}</span>
        <input class="mono" bind:value={aliasCommand} maxlength={MAX_COMMAND_LEN} autocomplete="off" spellcheck="false" readonly={savingAlias} />
      </label>
      <div class="actions">
        <button type="submit" class="btn-primary" disabled={savingAlias}>{t("aliases.saveAlias")}</button>
        <button type="button" class="btn-secondary" disabled={savingAlias} onclick={closeAliasForm}>{t("common.cancel")}</button>
      </div>
    </form>
  {/if}

  {#if error}<p class="error" role="alert">{error}</p>{/if}

  {#if confirming}
    <dialog class="confirm" bind:this={confirmation} oncancel={(event) => { event.preventDefault(); cancelReview(); }} role="alertdialog" aria-labelledby="multi-exec-confirm">
      {#if retrying}<p class="meta"><strong>{t("multiExec.retryConfirmNote")}</strong></p>{/if}
      <p id="multi-exec-confirm">
        <!-- eslint-disable-next-line svelte/no-useless-mustaches -- deliberate space before the sudo note -->
        {t("multiExec.confirmRunBefore")}<code>{command.trim()}</code>{#if useSudo && sudoOffered}{" "}<strong>{t("multiExec.confirmWithSudo")}</strong>{/if}{tn("multiExec.confirmOnCount", targets.length)}
      </p>
      <ul>
        {#each targets as server (server.id)}<li>{server.label} — {server.username}@{server.host}</li>{/each}
      </ul>
      {#if targets.some((s) => s.username === "root")}
        <p class="root-warning"><strong>{t("multiExec.rootWarningBefore")}</strong>{t("multiExec.rootWarningAfter", { servers: targets.filter((s) => s.username === "root").map((s) => s.label).join(", ") })}</p>
      {/if}
      <p class="meta">{t("multiExec.timeoutNote")}</p>
      <div class="actions">
        <button type="button" class="btn-primary" onclick={send}>{t("multiExec.confirmSend")}</button>
        <button type="button" class="btn-secondary" bind:this={cancelButton} onclick={cancelReview}>{t("common.cancel")}</button>
      </div>
    </dialog>
  {/if}

  {#if running}<p class="meta" role="status">{t("multiExec.sending")}</p>{/if}

  {#if results}
    {#if retry && (retry.retry.length > 0 || retry.skipped.length > 0)}
      <div class="retry-bar" role="group" aria-label={t("multiExec.retryGroupAria")}>
        {#if retry.retry.length > 0}
          <button type="button" class="btn-secondary" disabled={running} onclick={retryFailed}>
            <Icon name="undo" size={14} />{tn("multiExec.retryFailed", retry.retry.length)}
          </button>
        {/if}
        {#if retry.skipped.length > 0}
          <span class="meta">{t("multiExec.retrySkipped", { servers: retry.skipped.map(labelOf).join(", ") })}</span>
        {/if}
      </div>
    {/if}
    <MultiExecResults command={results.command} outcomes={results.outcomes} {servers} loadShellConfig={results.loadShellConfig} />
  {/if}

  </div>

  {#if view === "history"}
    <div role="tabpanel" aria-labelledby="multi-exec-tab-history">
      <MultiExecHistory bind:this={historyView} onReuse={reuseFromHistory} />
    </div>
  {/if}
</section>

<style>
  .multi-exec { container: multiexec / inline-size; flex: 1; min-height: 0; overflow: auto; display: flex; flex-direction: column; gap: 10px; padding: 10px 16px 16px; }
  .toolbar { display: flex; align-items: center; flex-wrap: wrap; gap: 8px 12px; }
  .toolbar-text { margin-right: auto; min-width: 0; }
  .title-row { display: flex; align-items: center; gap: 6px; }
  .toolbar h1 { margin: 0; font-size: var(--font-size-xl); font-weight: 700; letter-spacing: -0.02em; }
  .info { position: relative; display: inline-flex; }
  .info-btn { display: inline-flex; align-items: center; justify-content: center; width: 26px; height: 26px; padding: 0; border: 0; border-radius: 50%; background: transparent; color: var(--muted); cursor: pointer; transition: color var(--motion-fast) ease-out, background-color var(--motion-fast) ease-out; }
  .info-btn:hover, .info.open .info-btn { color: var(--accent); background: var(--surface-hover); }
  .tip { position: absolute; z-index: 20; top: calc(100% + 6px); left: 0; width: min(460px, calc(100cqw - 40px)); padding: 10px 12px; border: 1px solid var(--border-strong); border-radius: var(--radius-lg); background: var(--surface); color: var(--text); box-shadow: var(--shadow-lg); font-size: var(--font-size-sm); line-height: 1.5; font-weight: 400; visibility: hidden; opacity: 0; transform: translateY(-2px); transition: opacity var(--motion-fast) ease-out, transform var(--motion-fast) ease-out, visibility var(--motion-fast); }
  .info:hover .tip, .info:focus-within .tip, .info.open .tip { visibility: visible; opacity: 1; transform: none; }
  .view-tabs button { padding: 4px 12px; font-size: var(--font-size-sm); }
  .run-pane { display: flex; flex-direction: column; gap: 10px; }
  .run-pane[hidden] { display: none; }
  .meta { margin: 0; font-size: var(--font-size-sm); color: var(--muted); line-height: 1.45; }
  .request { display: grid; gap: 10px; grid-template-columns: minmax(0, 1fr); align-items: start; }
  .targets-col, .compose-col { display: grid; gap: 10px; min-width: 0; align-content: start; }
  @container multiexec (min-width: 880px) {
    .request { grid-template-columns: minmax(300px, 380px) minmax(0, 1fr); }
  }
  fieldset { border: 1px solid var(--border); border-radius: var(--radius-xl); box-shadow: var(--shadow-md); padding: 10px 12px; margin: 0; display: flex; flex-wrap: wrap; align-items: center; gap: 8px 16px; background: var(--surface); min-width: 0; }
  /* The "Command" tab already names this card: keep the label for screen readers only. */
  .command-label { position: absolute; width: 1px; height: 1px; margin: -1px; padding: 0; overflow: hidden; clip-path: inset(50%); white-space: nowrap; }
  .command .prompt-field, .command .sudo { flex: 1 1 100%; }
  .prompt-field { display: flex; align-items: center; gap: 10px; padding: 0 12px; border: 1px solid var(--border-control); border-radius: var(--radius-lg); background: var(--surface-alt); box-shadow: inset 0 1px 2px color-mix(in srgb, var(--text) 8%, transparent); transition: border-color var(--motion-fast) ease-out, box-shadow var(--motion-fast) ease-out; }
  .prompt-field:focus-within { border-color: var(--focus); box-shadow: 0 0 0 3px color-mix(in srgb, var(--focus) 28%, transparent); }
  .prompt { font-family: var(--font-mono); color: var(--accent); font-weight: 700; user-select: none; }
  .prompt-field input { flex: 1; min-width: 0; border: 0; background: transparent; box-shadow: none; padding: 7px 0; font-size: var(--font-size-md); outline: none; }
  .prompt-field input:focus-visible { box-shadow: none; }
  .options { display: flex; flex-wrap: wrap; align-items: center; gap: 8px 16px; }
  .option-field { flex-direction: row; align-items: center; gap: 8px; color: var(--muted); font-size: var(--font-size-sm); }
  .option-field select { width: auto; min-width: 84px; padding-top: 4px; padding-bottom: 4px; }
  .shell-config { min-height: 0; font-size: var(--font-size-sm); }
  .sudo { display: grid; gap: 8px; padding: 12px; border: 1px dashed var(--border-strong); border-radius: var(--radius-lg); max-width: 420px; }
  .command-actions { display: flex; flex-wrap: wrap; align-items: center; gap: 6px 10px; margin-left: auto; }
  .send, .retry-bar button { display: inline-flex; align-items: center; gap: 8px; }
  .send { padding: 5px 14px; font-size: var(--font-size-md); }
  .alias-save { border: 1px solid var(--border); border-radius: var(--radius-xl); box-shadow: var(--shadow-md); padding: 10px 12px; display: grid; gap: 8px; background: var(--surface); }
  .alias-save h2 { margin: 0; font-size: var(--font-size-lg); font-weight: 650; }
  .alias-save label { display: grid; gap: 5px; max-width: 520px; }
  .alias-save .actions { display: flex; gap: 8px; }
  .mono { font-family: var(--font-mono); }
  .error { margin: 0; padding: 10px 14px; border-radius: var(--radius-lg); color: var(--crit); background: color-mix(in srgb, var(--crit) 10%, var(--surface)); border: 1px solid color-mix(in srgb, var(--crit) 30%, transparent); font-size: var(--font-size-sm); }
  .confirm { width: min(560px, 92vw); color: var(--text); overflow-wrap: anywhere; border: 1px solid var(--border-strong); border-radius: var(--radius-xl); padding: 20px 22px; background: var(--surface); box-shadow: var(--shadow-lg); }
  .confirm::backdrop { background: color-mix(in srgb, black 45%, transparent); }
  .confirm p { margin: 0 0 8px; }
  .confirm code { display: inline-block; padding: 1px 7px; border-radius: var(--radius-sm); background: var(--surface-alt); border: 1px solid var(--border); font-size: var(--font-size-sm); }
  .root-warning { margin: 0 0 8px; padding: 9px 12px; border-radius: var(--radius-md); color: var(--crit); background: color-mix(in srgb, var(--crit) 10%, var(--surface)); border: 1px solid color-mix(in srgb, var(--crit) 30%, transparent); }
  .confirm ul { margin: 0 0 12px; padding: 0; list-style: none; display: grid; gap: 4px; font-size: var(--font-size-sm); }
  .confirm li { padding: 6px 10px; border-radius: var(--radius-md); background: var(--surface-alt); border: 1px solid var(--border); }
  .actions { display: flex; gap: 8px; padding-top: 6px; }
  .library { border: 1px solid var(--border); border-radius: var(--radius-xl); box-shadow: var(--shadow-md); padding: 10px 12px; display: grid; gap: 8px; background: var(--surface); min-width: 0; }
  .library-head { display: flex; align-items: center; gap: 4px 12px; flex-wrap: wrap; }
  .library-hint { flex: 1 1 240px; min-width: 0; }
  .library-head h2 { margin: 0; font-size: var(--font-size-md); font-weight: 650; letter-spacing: -0.01em; }
  .search { position: relative; display: inline-flex; align-items: center; flex: 0 1 220px; min-width: 160px; color: var(--muted); }
  .search :global(.icon) { position: absolute; left: 11px; pointer-events: none; }
  .search input { padding-left: 32px; }
  .library-group { display: grid; gap: 4px; }
  .library-group h3 { margin: 0; font-size: var(--font-size-sm); font-weight: 650; color: var(--muted); }
  .library-list { display: grid; grid-template-columns: repeat(auto-fill, minmax(180px, 1fr)); gap: 4px; }
  .library-entry { display: flex; align-items: stretch; min-width: 0; border: 1px solid var(--border); border-radius: var(--radius-lg); background: var(--surface-alt); transition: border-color var(--motion-fast) ease-out, background-color var(--motion-fast) ease-out; }
  .library-entry:hover { border-color: var(--accent); background: var(--surface-hover); }
  .library-entry:has(.library-item:focus-visible) { outline: 2px solid var(--focus); outline-offset: 2px; }
  .library-item { flex: 1; min-width: 0; display: grid; gap: 0; padding: 4px 8px; border: 0; background: transparent; color: var(--text); font: inherit; text-align: left; cursor: pointer; border-radius: var(--radius-lg); }
  .library-item:focus-visible { outline: none; }
  .library-item:disabled { cursor: default; opacity: 0.6; }
  .library-label { font-size: var(--font-size-sm); font-weight: 600; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .library-item code { color: var(--muted); font-size: var(--font-size-xs); overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .library-action { display: inline-flex; align-items: center; justify-content: center; width: 26px; border: 0; border-left: 1px solid var(--border); background: transparent; color: var(--muted); cursor: pointer; }
  .library-action:last-child { border-radius: 0 var(--radius-lg) var(--radius-lg) 0; }
  .library-action:hover:not(:disabled) { color: var(--text); background: var(--surface-hover); }
  .library-action.danger:hover:not(:disabled) { color: var(--crit); }
  .library-action:disabled { opacity: 0.35; cursor: default; }
  .retry-bar { display: flex; flex-wrap: wrap; align-items: center; gap: 8px 12px; }
  .retry-bar :global(.btn-secondary) { gap: 6px; }
</style>
