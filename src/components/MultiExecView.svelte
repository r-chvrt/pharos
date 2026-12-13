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
    <h1 id="multi-exec-title">{t("multiExec.title")}</h1>
    <button type="button" class="btn-secondary" onclick={onclose}>{t("common.backToClient")}</button>
  </header>
  <p class="meta">
    {t("multiExec.intro", {
      concurrency: CONCURRENCY,
      rootRule: allowRoot ? t("multiExec.rootAllowedNote") : t("multiExec.rootExcludedNote"),
    })}
    {#if preview} <strong>{t("common.browserPreviewDemo")}</strong>{/if}
  </p>

  <form class="request" onsubmit={review}>
    <ServerTargetSelector {servers} {tabStatus} {selected} {allowRoot} disabled={running} onChange={(next) => (selected = next)} />

    <section class="library" aria-labelledby="multi-exec-library-title">
      <div class="library-head">
        <h2 id="multi-exec-library-title">{t("aliases.libraryTitle")}</h2>
        <input
          type="search"
          bind:value={libraryQuery}
          placeholder={t("aliases.filterPlaceholder")}
          aria-label={t("aliases.filterAria")}
          spellcheck="false"
        />
      </div>
      <p class="meta">{t("aliases.examplesHint")}</p>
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
                  >✎</button>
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
                  >×</button>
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
                  >+</button>
                </span>
              {/each}
            </div>
          </div>
        {/if}
      {/if}
    </section>

    <fieldset disabled={running} class="command">
      <label for="multi-exec-command">{t("multiExec.commandLabel")}</label>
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
      <label for="multi-exec-timeout">{t("multiExec.timeoutLabel")}</label>
      <select id="multi-exec-timeout" bind:value={timeoutSec}>
        {#each TIMEOUT_OPTIONS as option (option)}
          <option value={option}>{t("common.seconds", { count: option })}</option>
        {/each}
      </select>
      <span></span>
      <label class="shell-config" title={t("multiExec.loadShellConfigHint")}>
        <input
          type="checkbox"
          bind:checked={loadShellConfig}
          disabled={useSudo}
          onchange={() => writeLoadShellConfig(loadShellConfig)}
        />
        {t("multiExec.loadShellConfig")}
      </label>
      {#if sudoServer}
        <span></span>
        <div class="sudo">
          {#if sudoOffered}
            <label><input type="checkbox" bind:checked={useSudo} /> {t("multiExec.useSudoOn", { label: sudoServer.label })}</label>
            {#if useSudo}
              <label for="multi-exec-password">{t("multiExec.sudoPasswordLabel")}</label>
              <input id="multi-exec-password" type="password" bind:value={password} autocomplete="off" spellcheck="false" />
            {/if}
          {:else if sudoCheck?.available === null}
            <span class="meta">{t("multiExec.checkingSudo")}</span>
          {/if}
        </div>
      {/if}
      <div class="command-actions">
        <button type="submit" class="btn-primary">{t("multiExec.reviewAndSend")}</button>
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
            {tn("multiExec.retryFailed", retry.retry.length)}
          </button>
        {/if}
        {#if retry.skipped.length > 0}
          <span class="meta">{t("multiExec.retrySkipped", { servers: retry.skipped.map(labelOf).join(", ") })}</span>
        {/if}
      </div>
    {/if}
    <MultiExecResults command={results.command} outcomes={results.outcomes} {servers} loadShellConfig={results.loadShellConfig} />
  {/if}

  <MultiExecHistory bind:this={historyView} onReuse={fillCommand} />
</section>

<style>
  .multi-exec { flex: 1; min-height: 0; overflow: auto; display: flex; flex-direction: column; gap: 12px; padding: 12px 16px; }
  .toolbar { display: flex; align-items: center; gap: 10px; }
  .toolbar h1 { margin: 0 auto 0 0; font-size: var(--font-size-2xl); }
  .meta { margin: 0; font-size: var(--font-size-sm); color: var(--muted); }
  .request { display: grid; gap: 12px; }
  fieldset { border: 1px solid var(--border); border-radius: 8px; padding: 10px 12px; margin: 0; display: grid; gap: 8px; }
  .command { grid-template-columns: auto minmax(0, 1fr); align-items: center; }
  .command-actions { grid-column: 2; display: flex; flex-wrap: wrap; align-items: center; gap: 8px 12px; }
  .alias-save { border: 1px solid var(--border); border-radius: 8px; padding: 10px 12px; display: grid; gap: 8px; background: var(--surface); }
  .alias-save h2 { margin: 0; font-size: var(--font-size-lg); }
  .alias-save label { display: grid; gap: 4px; max-width: 520px; }
  .alias-save .actions { display: flex; gap: 8px; }
  .mono { font-family: var(--font-mono); }
  .error { margin: 0; color: var(--crit); }
  .confirm { width: min(520px, 90vw); color: var(--text); overflow-wrap: anywhere; border: 1px solid var(--warn); border-radius: 8px; padding: 10px 12px; background: var(--surface); }
  .confirm p { margin: 0 0 6px; }
  .root-warning { margin: 0 0 6px; color: var(--crit); }
  .confirm ul { margin: 0 0 8px; padding-left: 18px; }
  .actions { display: flex; gap: 8px; }
  .sudo { display: grid; gap: 4px; }
  .library { border: 1px solid var(--border); border-radius: 8px; padding: 10px 12px; display: grid; gap: 8px; background: var(--surface); }
  .library-head { display: flex; align-items: center; justify-content: space-between; gap: 8px; flex-wrap: wrap; }
  .library-head h2 { margin: 0; font-size: var(--font-size-md); font-weight: 600; }
  .library-head input[type="search"] { min-width: 180px; }
  .library-group { display: grid; gap: 6px; }
  .library-group h3 { margin: 0; font-size: var(--font-size-xs); text-transform: uppercase; letter-spacing: 0.04em; color: var(--muted); }
  .library-list { display: flex; flex-wrap: wrap; gap: 6px; }
  .library-item { display: inline-flex; align-items: center; gap: 6px; max-width: 100%; padding: 4px 8px; border: 1px solid var(--border); border-radius: 6px; background: var(--surface-alt); color: var(--text); font: inherit; font-size: var(--font-size-sm); cursor: pointer; text-align: left; }
  .library-item:hover:not(:disabled) { border-color: var(--accent); background: var(--surface-hover); }
  .library-label { font-weight: 600; white-space: nowrap; }
  .library-item code { color: var(--muted); font-size: var(--font-size-xs); overflow: hidden; text-overflow: ellipsis; white-space: nowrap; max-width: 240px; }
  .shell-config { display: flex; align-items: center; gap: 6px; }
  .library-entry { display: inline-flex; align-items: stretch; gap: 2px; max-width: 100%; }
  .library-action { padding: 0 7px; border: 1px solid var(--border); border-radius: 6px; background: var(--surface-alt); color: var(--muted); font: inherit; cursor: pointer; }
  .library-action:hover:not(:disabled) { border-color: var(--accent); color: var(--text); }
  .library-action.danger:hover:not(:disabled) { border-color: var(--crit); color: var(--crit); }
  .library-action:disabled { opacity: 0.4; cursor: default; }
  .retry-bar { display: flex; flex-wrap: wrap; align-items: center; gap: 8px 12px; }
</style>
