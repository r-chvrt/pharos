<script lang="ts">
  import type { SshServerConfig } from "../lib/types";
  import type { TabState } from "../lib/ssh";
  import { isPreview } from "../lib/docker";
  import ServerTargetSelector from "./ServerTargetSelector.svelte";
  import MultiExecResults from "./MultiExecResults.svelte";
  import {
    commandProblem,
    connectBlocker,
    CONCURRENCY,
    DEFAULT_TIMEOUT,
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
    /** Setting: root servers meeting the root policy may receive the command. */
    allowRoot?: boolean;
    onclose: () => void;
  }

  let { servers, tabStatus, allowRoot = false, onclose }: Props = $props();

  let selected = $state<string[]>([]);
  let command = $state("");
  let timeoutSec = $state<number>(DEFAULT_TIMEOUT);
  let confirming = $state(false);
  let running = $state(false);
  let error = $state<string | null>(null);
  let results = $state<{ command: string; outcomes: ServerOutcome[] } | null>(null);
  let confirmButton = $state<HTMLButtonElement | null>(null);
  // sudo: one server only, offered after a read-only `id -nG` check; the password
  // lives in this field until the send, then is cleared whatever the outcome.
  let useSudo = $state(false);
  let password = $state("");
  let sudoCheck = $state<{ serverId: string; available: boolean | null } | null>(null);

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
  const requestKey = $derived(JSON.stringify([targets.map((s) => s.id), command.trim(), timeoutSec, useSudo]));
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
    if (confirming) confirmButton?.focus();
  });

  function review(event: SubmitEvent) {
    event.preventDefault();
    error = problem ?? (targets.length === 0 ? "Choisis au moins un serveur." : null);
    if (!error && targets.length > MAX_TARGETS) error = `${MAX_TARGETS} serveurs au plus par envoi.`;
    if (!error && useSudo && !password) error = "Saisis le mot de passe sudo.";
    reviewed = requestKey;
    confirming = !error;
  }

  async function send() {
    if (requestKey !== reviewed) {
      confirming = false;
      error = "La demande a changé depuis la vérification : vérifie à nouveau.";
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
          );
      results = { command: sudoTarget ? `sudo ${sent}` : sent, outcomes };
    } catch (err) {
      error = multiExecErrorMessage(err);
    } finally {
      running = false;
    }
  }
</script>

<section class="multi-exec" aria-labelledby="multi-exec-title">
  <header class="toolbar">
    <h1 id="multi-exec-title">Commande groupée</h1>
    <button type="button" class="btn-secondary" onclick={onclose}>Retour au client</button>
  </header>
  <p class="meta">
    Une commande d'une ligne, envoyée aux serveurs cochés ({CONCURRENCY} à la fois), avec les droits du compte SSH.
    Un terminal ouvert prête sa connexion ; sinon Pharos se connecte pour la commande puis se déconnecte. {allowRoot ? "Comptes root seulement s'ils sont autorisés (Paramètres)" : "Pas de compte root"} ; sudo seulement sur un serveur à la fois, si le compte est dans le groupe sudo ou wheel.
    La commande et sa sortie s'affichent en clair : n'y mets pas de secret.
    {#if preview}<strong>Aperçu navigateur : résultats de démonstration.</strong>{/if}
  </p>

  <form class="request" onsubmit={review}>
    <ServerTargetSelector {servers} {tabStatus} {selected} {allowRoot} disabled={running} onChange={(next) => (selected = next)} />

    <fieldset disabled={running} class="command">
      <label for="multi-exec-command">Commande</label>
      <input
        id="multi-exec-command"
        class="mono"
        bind:value={command}
        maxlength={MAX_COMMAND_LEN}
        autocomplete="off"
        spellcheck="false"
        placeholder="uptime"
        oninput={() => (confirming = false)}
      />
      <label for="multi-exec-timeout">Délai par serveur</label>
      <select id="multi-exec-timeout" bind:value={timeoutSec}>
        {#each TIMEOUT_OPTIONS as option (option)}
          <option value={option}>{option} s</option>
        {/each}
      </select>
      {#if sudoServer}
        <span></span>
        <div class="sudo">
          {#if sudoOffered}
            <label><input type="checkbox" bind:checked={useSudo} /> Exécuter avec sudo sur {sudoServer.label}</label>
            {#if useSudo}
              <label for="multi-exec-password">Mot de passe sudo (demandé à chaque fois, jamais enregistré)</label>
              <input id="multi-exec-password" type="password" bind:value={password} autocomplete="off" spellcheck="false" />
            {/if}
          {:else if sudoCheck?.available === null}
            <span class="meta">Vérification du groupe sudo…</span>
          {/if}
        </div>
      {/if}
      <button type="submit" class="btn-primary">Vérifier et envoyer…</button>
    </fieldset>
  </form>

  {#if error}<p class="error" role="alert">{error}</p>{/if}

  {#if confirming}
    <div class="confirm" role="alertdialog" aria-labelledby="multi-exec-confirm">
      <p id="multi-exec-confirm">
        Lancer <code>{command.trim()}</code>{#if useSudo && sudoOffered}{" "}<strong>avec sudo (root)</strong>{/if}
        sur {targets.length} serveur{targets.length > 1 ? "s" : ""} ?
      </p>
      <ul>
        {#each targets as server (server.id)}<li>{server.label} — {server.username}@{server.host}</li>{/each}
      </ul>
      {#if targets.some((s) => s.username === "root")}
        <p class="root-warning"><strong>Compte root</strong> sur {targets.filter((s) => s.username === "root").map((s) => s.label).join(", ")} : la commande y aura tous les droits.</p>
      {/if}
      <p class="meta">
        Si le délai expire, Pharos cesse d'attendre mais la commande peut continuer sur le serveur.
      </p>
      <div class="actions">
        <button type="button" class="btn-primary" bind:this={confirmButton} onclick={send}>Confirmer l'envoi</button>
        <button type="button" class="btn-secondary" onclick={() => (confirming = false)}>Annuler</button>
      </div>
    </div>
  {/if}

  {#if running}<p class="meta" role="status">Envoi en cours…</p>{/if}

  {#if results}
    <MultiExecResults command={results.command} outcomes={results.outcomes} {servers} />
  {/if}
</section>

<style>
  .multi-exec { flex: 1; min-height: 0; overflow: auto; display: flex; flex-direction: column; gap: 12px; padding: 12px 16px; }
  .toolbar { display: flex; align-items: center; gap: 10px; }
  .toolbar h1 { margin: 0 auto 0 0; font-size: var(--font-size-2xl); }
  .meta { margin: 0; font-size: var(--font-size-sm); color: var(--muted); }
  .request { display: grid; gap: 12px; }
  fieldset { border: 1px solid var(--border); border-radius: 8px; padding: 10px 12px; margin: 0; display: grid; gap: 8px; }
  .command { grid-template-columns: auto minmax(0, 1fr); align-items: center; }
  .command button { grid-column: 2; justify-self: start; }
  .mono { font-family: var(--font-mono); }
  .error { margin: 0; color: var(--crit); }
  .confirm { border: 1px solid var(--warn); border-radius: 8px; padding: 10px 12px; background: var(--surface); }
  .confirm p { margin: 0 0 6px; }
  .root-warning { margin: 0 0 6px; color: var(--crit); }
  .confirm ul { margin: 0 0 8px; padding-left: 18px; }
  .actions { display: flex; gap: 8px; }
  .sudo { display: grid; gap: 4px; }
</style>
