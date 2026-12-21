<script lang="ts">
  import { tick, untrack } from "svelte";
  import type { AppConfig, CommandAlias, SshServerConfig } from "../lib/types";
  import type { TabState } from "../lib/ssh";
  import { isPreview } from "../lib/docker";
  import { saveCommandAliases } from "../lib/backend";
  import Icon from "./Icon.svelte";
  import {
    aliasErrorMessage,
    aliasProblem,
    exampleCommands,
    filterAliases,
    MAX_ALIAS_LABEL_LEN,
    MAX_ALIASES,
    newAliasId,
  } from "../lib/aliases";
  import {
    CONCURRENCY,
    connectBlocker,
    DEFAULT_TIMEOUT,
    readLoadShellConfig,
    writeLoadShellConfig,
    MAX_COMMAND_LEN,
    MAX_TARGETS,
    multiExecApi,
    multiExecErrorMessage,
    selectableServers,
    TIMEOUT_OPTIONS,
    type ServerOutcome,
  } from "../lib/multi-exec";
  import ServerTargetSelector from "./ServerTargetSelector.svelte";
  import MultiExecResults from "./MultiExecResults.svelte";
  import { t, tn } from "../lib/locale";

  interface Props {
    /** Active server tab (pre-selected when eligible). */
    server: SshServerConfig;
    servers: SshServerConfig[];
    tabStatus: Record<string, TabState["status"]>;
    aliases: CommandAlias[];
    /** Setting: root servers meeting the root policy may receive the alias. */
    allowRoot?: boolean;
    onConfigSaved: (next: AppConfig) => void;
  }

  let { server, servers, tabStatus, aliases, allowRoot = false, onConfigSaved }: Props = $props();

  const preview = isPreview();
  const candidates = $derived(selectableServers(servers, allowRoot));
  const connected = (id: string) => tabStatus[id] === "connected";
  const blocker = (srv: SshServerConfig): string | null =>
    connected(srv.id) ? null : connectBlocker(srv);

  let query = $state("");
  let activeAliasId = $state<string | null>(null);
  let selectedServers = $state<string[]>(
    // Never pre-select a root server: root is always ticked by hand.
    untrack(() => (server.username !== "root" && !blocker(server) ? [server.id] : [])),
  );
  let timeoutSec = $state<number>(DEFAULT_TIMEOUT);
  let loadShellConfig = $state(readLoadShellConfig());

  // Send confirmation & execution state
  let confirmingSend = $state(false);
  let reviewedKey = $state("");
  let running = $state(false);
  let sendError = $state<string | null>(null);
  let results = $state<{ command: string; outcomes: ServerOutcome[]; loadShellConfig: boolean } | null>(null);
  let confirmSendBtn = $state<HTMLButtonElement | null>(null);

  // Alias create / edit dialog state
  let dialogMode = $state<"create" | "edit" | null>(null);
  let editingId = $state<string | null>(null);
  let formLabel = $state("");
  let formCommand = $state("");
  let formSubmitted = $state(false);
  let savingAlias = $state(false);
  let formError = $state<string | null>(null);
  let editorDialog = $state<HTMLDialogElement | null>(null);
  let labelInput = $state<HTMLInputElement | null>(null);

  // Alias delete confirmation dialog state
  let deleteTarget = $state<CommandAlias | null>(null);
  let deleting = $state(false);
  let deleteError = $state<string | null>(null);
  let deleteDialog = $state<HTMLDialogElement | null>(null);
  let cancelDeleteBtn = $state<HTMLButtonElement | null>(null);

  // Restore focus to a live element when a dialog closes.
  let sectionEl = $state<HTMLElement | null>(null);
  let newAliasBtn = $state<HTMLButtonElement | null>(null);
  let focusReturnEl: HTMLElement | null = null;

  const visibleAliases = $derived(filterAliases(aliases, query));
  const examples = $derived(exampleCommands());
  const visibleExamples = $derived(filterAliases(examples, query));
  const activeAlias = $derived(
    aliases.find((a) => a.id === activeAliasId) ?? examples.find((e) => e.id === activeAliasId) ?? null,
  );
  const targets = $derived(candidates.filter((s) => selectedServers.includes(s.id) && !blocker(s)));
  const atLimit = $derived(aliases.length >= MAX_ALIASES);
  let addingExampleId = $state<string | null>(null);

  const labelProblem = $derived.by(() => {
    if (!formSubmitted) return null;
    const code = aliasProblem({ label: formLabel, command: "true" });
    return code ? aliasErrorMessage(code) : null;
  });
  const cmdProblem = $derived.by(() => {
    if (!formSubmitted) return null;
    const code = aliasProblem({ label: "x", command: formCommand });
    return code ? aliasErrorMessage(code) : null;
  });

  const requestKey = $derived(
    JSON.stringify([activeAlias?.id ?? null, activeAlias?.command ?? "", targets.map((s) => s.id), timeoutSec, loadShellConfig]),
  );

  $effect(() => {
    if (confirmingSend && requestKey !== reviewedKey) confirmingSend = false;
  });

  // Drop stale selection when an alias is removed.
  $effect(() => {
    if (
      activeAliasId &&
      !aliases.some((a) => a.id === activeAliasId) &&
      !examples.some((e) => e.id === activeAliasId)
    ) {
      activeAliasId = null;
      confirmingSend = false;
    }
  });

  $effect(() => {
    if (dialogMode !== null && editorDialog) {
      if (!editorDialog.open) editorDialog.showModal();
      labelInput?.focus();
    }
  });

  $effect(() => {
    if (deleteTarget !== null && deleteDialog) {
      if (!deleteDialog.open) deleteDialog.showModal();
      cancelDeleteBtn?.focus();
    }
  });

  $effect(() => {
    if (confirmingSend) confirmSendBtn?.focus();
  });

  async function restoreFocus(preferredAliasId?: string | null) {
    const returnEl = focusReturnEl;
    focusReturnEl = null;
    await tick();
    if (preferredAliasId && sectionEl) {
      const aliasBtn = sectionEl.querySelector<HTMLButtonElement>(
        `.alias-pick[data-alias-id="${CSS.escape(preferredAliasId)}"]`,
      );
      if (aliasBtn) {
        aliasBtn.focus();
        return;
      }
    }
    if (returnEl?.isConnected) {
      returnEl.focus();
      return;
    }
    newAliasBtn?.focus();
  }

  function openCreate(trigger: HTMLElement | null) {
    focusReturnEl = trigger;
    dialogMode = "create";
    editingId = null;
    formLabel = "";
    formCommand = "";
    formSubmitted = false;
    formError = null;
  }

  function openEdit(alias: CommandAlias, trigger: HTMLElement | null) {
    focusReturnEl = trigger;
    dialogMode = "edit";
    editingId = alias.id;
    formLabel = alias.label;
    formCommand = alias.command;
    formSubmitted = false;
    formError = null;
  }

  function closeEditor(preferredAliasId?: string | null) {
    if (editorDialog?.open) editorDialog.close();
    dialogMode = null;
    editingId = null;
    formError = null;
    void restoreFocus(preferredAliasId);
  }

  function openDelete(alias: CommandAlias, trigger: HTMLElement | null) {
    focusReturnEl = trigger;
    deleteTarget = alias;
    deleteError = null;
  }

  function closeDelete(preferredAliasId?: string | null) {
    if (deleteDialog?.open) deleteDialog.close();
    deleteTarget = null;
    deleteError = null;
    void restoreFocus(preferredAliasId);
  }

  function onConfirmKeydown(event: KeyboardEvent) {
    if (event.key === "Escape") {
      event.preventDefault();
      confirmingSend = false;
    }
  }

  async function submitAlias(event: SubmitEvent) {
    event.preventDefault();
    formSubmitted = true;
    formError = null;

    const problemCode = aliasProblem({ label: formLabel, command: formCommand });
    if (problemCode) {
      formError = aliasErrorMessage(problemCode);
      return;
    }

    const cleanLabel = formLabel.trim();
    const cleanCommand = formCommand.trim();
    let nextAliases: CommandAlias[];
    let nextSelectedId: string;

    if (dialogMode === "edit" && editingId) {
      nextAliases = aliases.map((item) =>
        item.id === editingId ? { ...item, label: cleanLabel, command: cleanCommand } : item,
      );
      nextSelectedId = editingId;
    } else {
      if (aliases.length >= MAX_ALIASES) {
        formError = aliasErrorMessage("alias_too_many");
        return;
      }
      const id = newAliasId(aliases);
      nextAliases = [...aliases, { id, label: cleanLabel, command: cleanCommand }];
      nextSelectedId = id;
    }

    savingAlias = true;
    const created = dialogMode === "create";
    try {
      const saved = await saveCommandAliases({ aliases: nextAliases });
      onConfigSaved(saved);
      activeAliasId = nextSelectedId;
      closeEditor(created ? nextSelectedId : null);
    } catch (err) {
      formError = aliasErrorMessage(err);
    } finally {
      savingAlias = false;
    }
  }

  async function confirmDelete() {
    if (!deleteTarget || deleting) return;
    deleting = true;
    deleteError = null;
    const removedId = deleteTarget.id;
    const currentIndex = visibleAliases.findIndex((item) => item.id === removedId);
    const nextFocusId =
      currentIndex >= 0
        ? (visibleAliases[currentIndex + 1]?.id ?? visibleAliases[currentIndex - 1]?.id ?? null)
        : null;
    try {
      const saved = await saveCommandAliases({ aliases: aliases.filter((item) => item.id !== removedId) });
      onConfigSaved(saved);
      if (activeAliasId === removedId) activeAliasId = null;
      closeDelete(nextFocusId);
    } catch (err) {
      deleteError = aliasErrorMessage(err);
    } finally {
      deleting = false;
    }
  }

  async function addExampleToMyCommands(example: CommandAlias) {
    if (addingExampleId || atLimit) return;
    addingExampleId = example.id;
    sendError = null;
    try {
      const id = newAliasId(aliases);
      const nextAliases: CommandAlias[] = [
        ...aliases,
        { id, label: example.label, command: example.command },
      ];
      const saved = await saveCommandAliases({ aliases: nextAliases });
      onConfigSaved(saved);
      activeAliasId = id;
    } catch (err) {
      sendError = aliasErrorMessage(err);
    } finally {
      addingExampleId = null;
    }
  }

  function reviewSend(event: SubmitEvent) {
    event.preventDefault();
    if (!activeAlias) {
      sendError = t("aliases.chooseAlias");
      return;
    }
    const problemCode = aliasProblem({ label: activeAlias.label, command: activeAlias.command });
    sendError = problemCode ? aliasErrorMessage(problemCode) : (targets.length === 0 ? t("multiExec.chooseServer") : null);
    if (!sendError && targets.length > MAX_TARGETS) sendError = t("multiExec.tooManyTargets", { max: MAX_TARGETS });
    reviewedKey = requestKey;
    confirmingSend = !sendError;
  }

  async function executeSend() {
    if (!activeAlias) return;
    if (requestKey !== reviewedKey) {
      confirmingSend = false;
      sendError = t("multiExec.requestChanged");
      return;
    }
    confirmingSend = false;
    running = true;
    sendError = null;
    const cmd = activeAlias.command.trim();
    try {
      const outcomes = await multiExecApi.run(
        targets.map((s) => s.id),
        cmd,
        timeoutSec,
        loadShellConfig,
      );
      results = { command: cmd, outcomes, loadShellConfig };
    } catch (err) {
      sendError = multiExecErrorMessage(err);
    } finally {
      running = false;
    }
  }
</script>

<section class="command-view" aria-labelledby="command-view-title" bind:this={sectionEl}>
  <header class="toolbar">
    <h1 id="command-view-title">{t("aliases.title")}</h1>
    <input
      type="search"
      bind:value={query}
      placeholder={t("aliases.filterPlaceholder")}
      spellcheck="false"
      aria-label={t("aliases.filterAria")}
    />
    <button
      type="button"
      class="btn-primary"
      bind:this={newAliasBtn}
      disabled={atLimit}
      title={atLimit ? t("aliases.maxTitle", { max: MAX_ALIASES }) : t("aliases.newTitle")}
      onclick={(e) => openCreate(e.currentTarget)}
    >{t("aliases.newButton")}</button>
  </header>

  <p class="meta">
    {t("aliases.intro", {
      concurrency: CONCURRENCY,
      rootNote: allowRoot ? "" : t("aliases.introNoRoot"),
    })}
    {#if preview} <strong>{t("common.browserPreviewDemo")}</strong>{/if}
  </p>

  <div class="layout">
    <div class="alias-list-panel">
      {#if aliases.length === 0}
        <div class="empty-state">
          <h2>{t("aliases.emptyTitle")}</h2>
          <p class="meta">{t("aliases.emptyHint")}</p>
          <button type="button" class="btn-primary" onclick={(e) => openCreate(e.currentTarget)}>
            {t("aliases.createFirst")}
          </button>
        </div>
      {:else}
        <h2 class="group-title">{t("aliases.myCommands")}</h2>
        {#if visibleAliases.length === 0}
          <p class="meta">{t("aliases.noMatch", { query: query.trim() })}</p>
        {:else}
          <ul class="alias-list" aria-label={t("aliases.listAria")}>
            {#each visibleAliases as alias (alias.id)}
              {@const isSelected = activeAliasId === alias.id}
              <li class:selected={isSelected}>
                <button
                  type="button"
                  class="alias-pick"
                  data-alias-id={alias.id}
                  aria-pressed={isSelected}
                  onclick={() => {
                    activeAliasId = alias.id;
                    sendError = null;
                    confirmingSend = false;
                  }}
                >
                  <span class="alias-label">{alias.label}</span>
                  <code class="alias-cmd" title={alias.command}>{alias.command}</code>
                </button>
                <div class="alias-row-actions">
                  <button
                    type="button"
                    class="btn-ghost icon-action"
                    title={t("common.edit")}
                    aria-label={t("aliases.editAria", { label: alias.label })}
                    onclick={(e) => openEdit(alias, e.currentTarget)}
                  ><Icon name="edit" size={13} /></button>
                  <button
                    type="button"
                    class="btn-ghost danger icon-action"
                    title={t("common.delete")}
                    aria-label={t("aliases.deleteAria", { label: alias.label })}
                    onclick={(e) => openDelete(alias, e.currentTarget)}
                  ><Icon name="close" size={13} /></button>
                </div>
              </li>
            {/each}
          </ul>
        {/if}
      {/if}

      <div class="examples-section">
        <h2 class="group-title">{t("aliases.examplesTitle")}</h2>
        {#if visibleExamples.length === 0}
          <p class="meta">{t("aliases.noLibraryMatch", { query: query.trim() })}</p>
        {:else}
          <ul class="alias-list" aria-label={t("aliases.examplesTitle")}>
            {#each visibleExamples as example (example.id)}
              {@const isSelected = activeAliasId === example.id}
              <li class:selected={isSelected}>
                <button
                  type="button"
                  class="alias-pick"
                  data-alias-id={example.id}
                  aria-pressed={isSelected}
                  onclick={() => {
                    activeAliasId = example.id;
                    sendError = null;
                    confirmingSend = false;
                  }}
                >
                  <span class="alias-label">{example.label}</span>
                  <code class="alias-cmd" title={example.command}>{example.command}</code>
                </button>
                <div class="alias-row-actions">
                  <button
                    type="button"
                    class="btn-ghost icon-action"
                    disabled={atLimit || addingExampleId === example.id}
                    title={atLimit ? t("aliases.maxTitle", { max: MAX_ALIASES }) : t("aliases.addToMyCommands")}
                    aria-label={t("aliases.addToMyCommandsAria", { label: example.label })}
                    onclick={() => addExampleToMyCommands(example)}
                  ><Icon name="plus" size={13} /></button>
                </div>
              </li>
            {/each}
          </ul>
        {/if}
      </div>
    </div>

    <div class="runner-panel">
        {#if !activeAlias}
          <p class="meta">{t("aliases.selectHint")}</p>
        {:else}
          <div class="selected-preview">
            <h2>{activeAlias.label}</h2>
            <pre class="mono preview-cmd">{activeAlias.command}</pre>
          </div>

          <form class="send-form" onsubmit={reviewSend}>
            <ServerTargetSelector
              {servers}
              {tabStatus}
              selected={selectedServers}
              {allowRoot}
              disabled={running}
              onChange={(next) => (selectedServers = next)}
            />

            <div class="send-controls">
              <label for="alias-timeout">{t("multiExec.timeoutLabel")}</label>
              <select id="alias-timeout" bind:value={timeoutSec} disabled={running}>
                {#each TIMEOUT_OPTIONS as option (option)}
                  <option value={option}>{t("common.seconds", { count: option })}</option>
                {/each}
              </select>
              <label class="shell-config" title={t("multiExec.loadShellConfigHint")}>
                <input
                  type="checkbox"
                  bind:checked={loadShellConfig}
                  disabled={running}
                  onchange={() => writeLoadShellConfig(loadShellConfig)}
                />
                {t("multiExec.loadShellConfig")}
              </label>
              <button type="submit" class="btn-primary with-icon" disabled={running}><Icon name="send" size={14} />{t("multiExec.reviewAndSend")}</button>
            </div>
          </form>

          {#if sendError}
            <p class="error" role="alert">{sendError}</p>
          {/if}

          {#if confirmingSend}
            <div
              class="confirm"
              role="alertdialog"
              aria-labelledby="alias-send-confirm"
              tabindex="-1"
              onkeydown={onConfirmKeydown}
            >
              <p id="alias-send-confirm">
                {t("aliases.confirmBefore")}<strong>{activeAlias.label}</strong> (<code>{activeAlias.command}</code>){tn("multiExec.confirmOnCount", targets.length)}
              </p>
              <ul>
                {#each targets as srv (srv.id)}
                  <li>{srv.label} — {srv.username}@{srv.host}</li>
                {/each}
              </ul>
              {#if targets.some((s) => s.username === "root")}
                <p class="root-warning"><strong>{t("multiExec.rootWarningBefore")}</strong>{t("multiExec.rootWarningAfter", { servers: targets.filter((s) => s.username === "root").map((s) => s.label).join(", ") })}</p>
              {/if}
              <p class="meta">{t("multiExec.timeoutNote")}</p>
              <div class="actions">
                <button type="button" class="btn-primary" bind:this={confirmSendBtn} onclick={executeSend}>
                  {t("multiExec.confirmSend")}
                </button>
                <button type="button" class="btn-secondary" onclick={() => (confirmingSend = false)}>
                  {t("common.cancel")}
                </button>
              </div>
            </div>
          {/if}

          {#if running}
            <p class="meta" role="status" aria-live="polite">{t("multiExec.sending")}</p>
          {/if}

          {#if results}
            <MultiExecResults command={results.command} outcomes={results.outcomes} {servers} loadShellConfig={results.loadShellConfig} />
          {/if}
        {/if}
      </div>
    </div>
</section>

{#if dialogMode !== null}
  <dialog
    class="modal"
    bind:this={editorDialog}
    aria-labelledby="alias-dialog-title"
    oncancel={(e) => {
      e.preventDefault();
      if (!savingAlias) closeEditor();
    }}
  >
    <h2 id="alias-dialog-title">{dialogMode === "edit" ? t("aliases.editDialogTitle") : t("aliases.newDialogTitle")}</h2>
    <p class="meta">
      {t("aliases.dialogHintBefore")}<code>config.json</code>{t("aliases.dialogHintMiddle")}<code>sudo</code>{t("aliases.dialogHintAfter")}
    </p>
    <form class="modal-form" onsubmit={submitAlias}>
      <label for="alias-label-input">{t("aliases.labelField")}</label>
      <input
        id="alias-label-input"
        bind:this={labelInput}
        bind:value={formLabel}
        maxlength={MAX_ALIAS_LABEL_LEN}
        autocomplete="off"
        placeholder={t("aliases.labelPlaceholder")}
        aria-invalid={labelProblem ? "true" : undefined}
      />
      {#if labelProblem}<p class="error" role="alert">{labelProblem}</p>{/if}

      <label for="alias-cmd-input">{t("aliases.commandField")}</label>
      <input
        id="alias-cmd-input"
        class="mono"
        bind:value={formCommand}
        maxlength={MAX_COMMAND_LEN}
        autocomplete="off"
        spellcheck="false"
        placeholder="df -h"
        aria-invalid={cmdProblem ? "true" : undefined}
      />
      {#if cmdProblem}<p class="error" role="alert">{cmdProblem}</p>{/if}

      {#if formError && formError !== labelProblem && formError !== cmdProblem}
        <p class="error" role="alert">{formError}</p>
      {/if}

      <div class="actions">
        <button type="submit" class="btn-primary" disabled={savingAlias}>
          {savingAlias ? t("common.saving") : t("common.save")}
        </button>
        <button type="button" class="btn-secondary" disabled={savingAlias} onclick={() => closeEditor()}>
          {t("common.cancel")}
        </button>
      </div>
    </form>
  </dialog>
{/if}

{#if deleteTarget !== null}
  <dialog
    class="modal"
    bind:this={deleteDialog}
    role="alertdialog"
    aria-labelledby="alias-delete-title"
    oncancel={(e) => {
      e.preventDefault();
      if (!deleting) closeDelete();
    }}
  >
    <h2 id="alias-delete-title">{t("aliases.deleteTitle", { label: deleteTarget.label })}</h2>
    <p class="meta">{t("aliases.deleteCommandPrefix")} <code>{deleteTarget.command}</code></p>
    {#if deleteError}<p class="error" role="alert">{deleteError}</p>{/if}
    <div class="actions">
      <button type="button" class="btn-secondary" bind:this={cancelDeleteBtn} disabled={deleting} onclick={() => closeDelete()}>
        {t("common.cancel")}
      </button>
      <button type="button" class="btn-primary" disabled={deleting} onclick={confirmDelete}>
        {deleting ? t("common.deleting") : t("common.delete")}
      </button>
    </div>
  </dialog>
{/if}

<style>
  .command-view { flex: 1; min-height: 0; overflow: auto; display: flex; flex-direction: column; gap: 12px; padding: 14px 20px 20px; }
  .toolbar { display: flex; align-items: center; flex-wrap: wrap; gap: 10px; }
  .toolbar h1 { margin: 0 auto 0 0; font-size: var(--font-size-2xl); font-weight: 700; letter-spacing: -0.02em; }
  .toolbar input[type="search"] { width: auto; flex: 0 1 260px; min-width: min(180px, 100%); }
  .meta { margin: 0; font-size: var(--font-size-sm); color: var(--muted); }
  .empty-state { border: 1px solid var(--border); border-radius: var(--radius-xl); box-shadow: var(--shadow-md); padding: 20px; background: var(--surface); display: grid; gap: 10px; justify-items: start; text-align: left; max-width: 560px; }
  .empty-state h2 { margin: 0; font-size: var(--font-size-lg); }
  .layout { display: grid; grid-template-columns: minmax(260px, 1fr) minmax(300px, 1.2fr); gap: 14px; align-items: start; }
  @media (max-width: 820px) { .layout { grid-template-columns: 1fr; } }
  .alias-list { list-style: none; margin: 0; padding: 0; display: grid; gap: 6px; }
  .alias-list li { display: flex; align-items: center; gap: 6px; border: 1px solid var(--border); border-radius: var(--radius-lg); padding: 6px 8px; background: var(--surface-alt); min-width: 0; transition: border-color var(--motion-fast) ease-out, background-color var(--motion-fast) ease-out; }
  .alias-list li:hover { border-color: var(--accent); background: var(--surface-hover); }
  .alias-list li.selected { border-color: var(--accent); background: color-mix(in srgb, var(--accent) 8%, var(--surface)); }
  .alias-pick { flex: 1; min-width: 0; border: 0; background: transparent; color: inherit; font: inherit; text-align: left; display: flex; flex-direction: column; gap: 2px; padding: 2px 4px; cursor: pointer; }
  .alias-label { font-weight: 600; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .alias-cmd { font-family: var(--font-mono); font-size: var(--font-size-sm); color: var(--muted); overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .alias-row-actions { display: flex; gap: 4px; flex-shrink: 0; }
  .alias-row-actions .danger { color: var(--crit); }
  .with-icon { display: inline-flex; align-items: center; gap: 6px; }
  .icon-action { display: inline-flex; align-items: center; justify-content: center; padding: 5px; }
  .alias-list-panel { display: grid; gap: 12px; border: 1px solid var(--border); border-radius: var(--radius-xl); box-shadow: var(--shadow-md); background: var(--surface); padding: 12px 14px; }
  .group-title { margin: 0; font-size: var(--font-size-xs); text-transform: uppercase; letter-spacing: 0.04em; color: var(--muted); }
  .examples-section { display: grid; gap: 6px; }
  .runner-panel { display: grid; gap: 12px; min-width: 0; }
  .selected-preview { border: 1px solid var(--border); border-radius: var(--radius-xl); box-shadow: var(--shadow-md); background: var(--surface); padding: 12px 14px; }
  .selected-preview h2 { margin: 0 0 6px; font-size: var(--font-size-lg); }
  .preview-cmd { margin: 0; padding: 8px 10px; border-radius: var(--radius-lg); border: 1px solid var(--border); background: var(--surface-alt); font-size: var(--font-size-sm); white-space: pre-wrap; word-break: break-word; }
  .send-form { display: grid; gap: 10px; }
  .send-controls { display: flex; flex-wrap: wrap; align-items: center; gap: 10px; border: 1px solid var(--border); border-radius: var(--radius-xl); box-shadow: var(--shadow-md); background: var(--surface); padding: 10px 14px; }
  .send-controls select { width: auto; }
  .shell-config { display: flex; flex-direction: row; align-items: center; gap: 6px; color: var(--text); font-size: var(--font-size-sm); }
  .mono { font-family: var(--font-mono); }
  .error { margin: 0; color: var(--crit); font-size: var(--font-size-sm); }
  .confirm { border: 1px solid color-mix(in srgb, var(--warn) 45%, var(--border)); border-radius: var(--radius-xl); padding: 12px 14px; background: color-mix(in srgb, var(--warn) 7%, var(--surface)); }
  .confirm p { margin: 0 0 6px; }
  .root-warning { margin: 0 0 6px; color: var(--crit); }
  .confirm ul { margin: 0 0 8px; padding-left: 18px; }
  .actions { display: flex; gap: 8px; flex-wrap: wrap; }
  dialog.modal { width: min(480px, calc(100% - 32px)); margin: auto; color: var(--text); background: var(--surface); border: 1px solid var(--border-strong); border-radius: var(--radius-xl); padding: 18px 20px; gap: 10px; box-shadow: var(--shadow-lg); }
  dialog.modal[open] { display: grid; }
  dialog.modal::backdrop { background: color-mix(in srgb, black 45%, transparent); }
  dialog.modal h2 { margin: 0; font-size: var(--font-size-lg); }
  .modal-form { display: grid; gap: 8px; }
  .modal-form label { font-size: var(--font-size-sm); font-weight: 600; }
</style>
