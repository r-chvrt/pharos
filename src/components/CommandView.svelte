<script lang="ts">
  import { tick, untrack } from "svelte";
  import type { AppConfig, CommandAlias, SshServerConfig } from "../lib/types";
  import type { TabState } from "../lib/ssh";
  import { isPreview } from "../lib/docker";
  import { saveCommandAliases } from "../lib/backend";
  import {
    aliasErrorMessage,
    aliasProblem,
    filterAliases,
    MAX_ALIAS_LABEL_LEN,
    MAX_ALIASES,
    newAliasId,
  } from "../lib/aliases";
  import {
    CONCURRENCY,
    connectBlocker,
    DEFAULT_TIMEOUT,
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

  // Send confirmation & execution state
  let confirmingSend = $state(false);
  let reviewedKey = $state("");
  let running = $state(false);
  let sendError = $state<string | null>(null);
  let results = $state<{ command: string; outcomes: ServerOutcome[] } | null>(null);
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
  const activeAlias = $derived(aliases.find((a) => a.id === activeAliasId) ?? null);
  const targets = $derived(candidates.filter((s) => selectedServers.includes(s.id) && !blocker(s)));
  const atLimit = $derived(aliases.length >= MAX_ALIASES);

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
    JSON.stringify([activeAlias?.id ?? null, activeAlias?.command ?? "", targets.map((s) => s.id), timeoutSec]),
  );

  $effect(() => {
    if (confirmingSend && requestKey !== reviewedKey) confirmingSend = false;
  });

  // Drop stale selection when an alias is removed.
  $effect(() => {
    if (activeAliasId && !aliases.some((a) => a.id === activeAliasId)) {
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

  function reviewSend(event: SubmitEvent) {
    event.preventDefault();
    if (!activeAlias) {
      sendError = "Choisis un alias dans la liste.";
      return;
    }
    const problemCode = aliasProblem({ label: activeAlias.label, command: activeAlias.command });
    sendError = problemCode ? aliasErrorMessage(problemCode) : (targets.length === 0 ? "Choisis au moins un serveur." : null);
    if (!sendError && targets.length > MAX_TARGETS) sendError = `${MAX_TARGETS} serveurs au plus par envoi.`;
    reviewedKey = requestKey;
    confirmingSend = !sendError;
  }

  async function executeSend() {
    if (!activeAlias) return;
    if (requestKey !== reviewedKey) {
      confirmingSend = false;
      sendError = "La demande a changé depuis la vérification : vérifie à nouveau.";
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
      );
      results = { command: cmd, outcomes };
    } catch (err) {
      sendError = multiExecErrorMessage(err);
    } finally {
      running = false;
    }
  }
</script>

<section class="command-view" aria-labelledby="command-view-title" bind:this={sectionEl}>
  <header class="toolbar">
    <h1 id="command-view-title">Commandes</h1>
    {#if aliases.length > 0}
      <input
        type="search"
        bind:value={query}
        placeholder="Filtrer les alias…"
        spellcheck="false"
        aria-label="Filtrer les alias"
      />
    {/if}
    <button
      type="button"
      class="btn-primary"
      bind:this={newAliasBtn}
      disabled={atLimit}
      title={atLimit ? `${MAX_ALIASES} alias au plus` : "Ajouter un alias de commande"}
      onclick={(e) => openCreate(e.currentTarget)}
    >+ Nouvel alias</button>
  </header>

  <p class="meta">
    Ces commandes sont enregistrées en clair dans la configuration : n'y mets jamais de mot de passe ni de jeton.
    Un alias est une commande d'une seule ligne, envoyée via le moteur multi-serveurs ({CONCURRENCY} serveurs à la fois{allowRoot ? "" : ", hors comptes root"}).
    {#if preview}<strong>Aperçu navigateur : résultats de démonstration.</strong>{/if}
  </p>

  {#if aliases.length === 0}
    <div class="empty-state">
      <h2>Aucun alias enregistré</h2>
      <p class="meta">
        Crée des commandes favorites (une seule ligne, sans secret) pour les envoyer rapidement à un ou plusieurs serveurs avec confirmation préalable.
      </p>
      <button type="button" class="btn-primary" onclick={(e) => openCreate(e.currentTarget)}>
        Créer un premier alias
      </button>
    </div>
  {:else}
    <div class="layout">
      <div class="alias-list-panel">
        {#if visibleAliases.length === 0}
          <p class="meta">Aucun alias ne correspond à « {query.trim()} ».</p>
        {:else}
          <ul class="alias-list" aria-label="Alias enregistrés">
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
                    class="btn-ghost"
                    aria-label={`Modifier ${alias.label}`}
                    onclick={(e) => openEdit(alias, e.currentTarget)}
                  >Modifier</button>
                  <button
                    type="button"
                    class="btn-ghost danger"
                    aria-label={`Supprimer ${alias.label}`}
                    onclick={(e) => openDelete(alias, e.currentTarget)}
                  >Supprimer</button>
                </div>
              </li>
            {/each}
          </ul>
        {/if}
      </div>

      <div class="runner-panel">
        {#if !activeAlias}
          <p class="meta">Sélectionne un alias dans la liste pour choisir les serveurs et lancer l'envoi.</p>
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
              <label for="alias-timeout">Délai par serveur</label>
              <select id="alias-timeout" bind:value={timeoutSec} disabled={running}>
                {#each TIMEOUT_OPTIONS as option (option)}
                  <option value={option}>{option} s</option>
                {/each}
              </select>
              <button type="submit" class="btn-primary" disabled={running}>Vérifier et envoyer…</button>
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
                Lancer <strong>{activeAlias.label}</strong> (<code>{activeAlias.command}</code>) sur {targets.length} serveur{targets.length > 1 ? "s" : ""} ?
              </p>
              <ul>
                {#each targets as srv (srv.id)}
                  <li>{srv.label} — {srv.username}@{srv.host}</li>
                {/each}
              </ul>
              {#if targets.some((s) => s.username === "root")}
                <p class="root-warning"><strong>Compte root</strong> sur {targets.filter((s) => s.username === "root").map((s) => s.label).join(", ")} : la commande y aura tous les droits.</p>
              {/if}
              <p class="meta">
                Si le délai expire, Pharos cesse d'attendre mais la commande peut continuer sur le serveur.
              </p>
              <div class="actions">
                <button type="button" class="btn-primary" bind:this={confirmSendBtn} onclick={executeSend}>
                  Confirmer l'envoi
                </button>
                <button type="button" class="btn-secondary" onclick={() => (confirmingSend = false)}>
                  Annuler
                </button>
              </div>
            </div>
          {/if}

          {#if running}
            <p class="meta" role="status" aria-live="polite">Envoi en cours…</p>
          {/if}

          {#if results}
            <MultiExecResults command={results.command} outcomes={results.outcomes} {servers} />
          {/if}
        {/if}
      </div>
    </div>
  {/if}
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
    <h2 id="alias-dialog-title">{dialogMode === "edit" ? "Modifier l'alias" : "Nouvel alias"}</h2>
    <p class="meta">
      Stocké en clair dans <code>config.json</code> : n'y mets jamais de mot de passe ni de jeton. Commande d'une seule ligne, sans <code>sudo</code>.
    </p>
    <form class="modal-form" onsubmit={submitAlias}>
      <label for="alias-label-input">Libellé</label>
      <input
        id="alias-label-input"
        bind:this={labelInput}
        bind:value={formLabel}
        maxlength={MAX_ALIAS_LABEL_LEN}
        autocomplete="off"
        placeholder="Ex. Espace disque"
        aria-invalid={labelProblem ? "true" : undefined}
      />
      {#if labelProblem}<p class="error" role="alert">{labelProblem}</p>{/if}

      <label for="alias-cmd-input">Commande (une ligne)</label>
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
          {savingAlias ? "Enregistrement…" : "Enregistrer"}
        </button>
        <button type="button" class="btn-secondary" disabled={savingAlias} onclick={() => closeEditor()}>
          Annuler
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
    <h2 id="alias-delete-title">Supprimer l'alias « {deleteTarget.label} » ?</h2>
    <p class="meta">Commande : <code>{deleteTarget.command}</code></p>
    {#if deleteError}<p class="error" role="alert">{deleteError}</p>{/if}
    <div class="actions">
      <button type="button" class="btn-secondary" bind:this={cancelDeleteBtn} disabled={deleting} onclick={() => closeDelete()}>
        Annuler
      </button>
      <button type="button" class="btn-primary" disabled={deleting} onclick={confirmDelete}>
        {deleting ? "Suppression…" : "Supprimer"}
      </button>
    </div>
  </dialog>
{/if}

<style>
  .command-view { flex: 1; min-height: 0; overflow: auto; display: flex; flex-direction: column; gap: 12px; padding: 12px 16px; }
  .toolbar { display: flex; align-items: center; flex-wrap: wrap; gap: 10px; }
  .toolbar h1 { margin: 0 auto 0 0; font-size: var(--font-size-2xl); }
  .toolbar input[type="search"] { min-width: 200px; }
  .meta { margin: 0; font-size: var(--font-size-sm); color: var(--muted); }
  .empty-state { border: 1px solid var(--border); border-radius: 8px; padding: 20px; background: var(--surface); display: grid; gap: 10px; justify-items: start; text-align: left; max-width: 560px; }
  .empty-state h2 { margin: 0; font-size: var(--font-size-lg); }
  .layout { display: grid; grid-template-columns: minmax(260px, 1fr) minmax(300px, 1.2fr); gap: 14px; align-items: start; }
  @media (max-width: 820px) { .layout { grid-template-columns: 1fr; } }
  .alias-list { list-style: none; margin: 0; padding: 0; display: grid; gap: 6px; }
  .alias-list li { display: flex; align-items: center; gap: 6px; border: 1px solid var(--border); border-radius: 8px; padding: 6px 8px; background: var(--surface); min-width: 0; }
  .alias-list li.selected { border-color: var(--accent); background: var(--surface-hover); }
  .alias-pick { flex: 1; min-width: 0; border: 0; background: transparent; color: inherit; font: inherit; text-align: left; display: flex; flex-direction: column; gap: 2px; padding: 2px 4px; cursor: pointer; }
  .alias-label { font-weight: 600; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .alias-cmd { font-family: var(--font-mono); font-size: var(--font-size-sm); color: var(--muted); overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .alias-row-actions { display: flex; gap: 4px; flex-shrink: 0; }
  .alias-row-actions .danger { color: var(--crit); }
  .runner-panel { display: grid; gap: 12px; min-width: 0; }
  .selected-preview h2 { margin: 0 0 6px; font-size: var(--font-size-lg); }
  .preview-cmd { margin: 0; padding: 8px 10px; border-radius: 6px; border: 1px solid var(--border); background: var(--surface-alt); font-size: var(--font-size-sm); white-space: pre-wrap; word-break: break-word; }
  .send-form { display: grid; gap: 10px; }
  .send-controls { display: flex; flex-wrap: wrap; align-items: center; gap: 10px; }
  .mono { font-family: var(--font-mono); }
  .error { margin: 0; color: var(--crit); font-size: var(--font-size-sm); }
  .confirm { border: 1px solid var(--warn); border-radius: 8px; padding: 10px 12px; background: var(--surface); }
  .confirm p { margin: 0 0 6px; }
  .root-warning { margin: 0 0 6px; color: var(--crit); }
  .confirm ul { margin: 0 0 8px; padding-left: 18px; }
  .actions { display: flex; gap: 8px; flex-wrap: wrap; }
  dialog.modal { width: min(480px, calc(100% - 32px)); margin: auto; color: var(--text); background: var(--surface); border: 1px solid var(--border-strong); border-radius: 10px; padding: 16px; gap: 10px; box-shadow: var(--shadow-lg); }
  dialog.modal[open] { display: grid; }
  dialog.modal::backdrop { background: rgba(0, 0, 0, 0.45); }
  dialog.modal h2 { margin: 0; font-size: var(--font-size-lg); }
  .modal-form { display: grid; gap: 8px; }
  .modal-form label { font-size: var(--font-size-sm); font-weight: 600; }
</style>
