<script lang="ts">
  import { errorText } from "../lib/errors";
  import { onMount } from "svelte";
  import {
    emptyForm,
    fingerprintAfterEdit,
    formFromServer,
    formToInput,
    secretLabel,
    sshApi,
    validateForm,
    type ServerForm,
    type SshKeyListing,
    type SshTestResult,
  } from "../lib/ssh";
  import type { AppConfig, SshServerConfig } from "../lib/types";
  import { SERVER_ICONS, readServerIcons, saveServerIcon, serverInitials, type ServerIcon } from "../lib/server-icons";

  interface Props {
    server: SshServerConfig | null;
    onsaved: (config: AppConfig, serverId: string | null) => void;
    oncancel: () => void;
  }

  let { server, onsaved, oncancel }: Props = $props();

  let form = $state<ServerForm>(emptyForm());
  let keys = $state<SshKeyListing>({ dir: null, keys: [] });
  let error = $state<string | null>(null);
  let saving = $state(false);
  let testing = $state(false);
  let testResult = $state<SshTestResult | null>(null);
  let confirmDelete = $state(false);
  let icon = $state<ServerIcon | null>(null);

  $effect(() => {
    form = server ? formFromServer(server) : emptyForm();
    icon = server ? (readServerIcons()[server.id] ?? null) : null;
    testResult = null;
    error = null;
    confirmDelete = false;
  });

  onMount(async () => {
    keys = await sshApi.listKeys().catch(() => ({ dir: null, keys: [] }));
  });

  async function save() {
    error = validateForm(form);
    if (error) return;
    saving = true;
    try {
      const config = await sshApi.upsert(
        formToInput({ ...form, hostKeyFingerprint: fingerprintAfterEdit(server, form) }),
      );
      const saved = config.sshServers.find((s) => s.id === form.id) ?? config.sshServers.at(-1) ?? null;
      form.secret = "";
      if (saved) saveServerIcon(saved.id, icon);
      onsaved(config, saved?.id ?? null);
    } catch (err) {
      error = errorText(err);
    } finally {
      saving = false;
    }
  }

  async function testConnection() {
    if (!server) return;
    testing = true;
    testResult = null;
    try {
      testResult = await sshApi.test(server.id);
    } catch (err) {
      error = errorText(err);
    } finally {
      testing = false;
    }
  }

  async function trustFromTest(fingerprint: string) {
    if (!server) return;
    const config = await sshApi.trust(server.id, fingerprint);
    onsaved(config, server.id);
    testResult = null;
  }

  async function remove() {
    if (!server) return;
    if (!confirmDelete) {
      confirmDelete = true;
      return;
    }
    const config = await sshApi.remove(server.id);
    saveServerIcon(server.id, null);
    onsaved(config, null);
  }
</script>

<form
  class="ssh-form"
  onsubmit={(e) => {
    e.preventDefault();
    void save();
  }}
>
  <h2>{server ? `Modifier ${server.label}` : "Nouveau serveur SSH"}</h2>

  <div class="grid">
    <label>
      Nom
      <input bind:value={form.label} placeholder="Zephyr" maxlength="64" required />
    </label>
    <label>
      Hôte
      <input bind:value={form.host} placeholder="203.0.113.10" required />
    </label>
    <label>
      Port
      <input bind:value={form.port} inputmode="numeric" required />
    </label>
    <label>
      Utilisateur
      <input bind:value={form.username} placeholder="deploy" autocomplete="off" required />
    </label>
  </div>

  <fieldset>
    <legend>Icône dans la barre latérale</legend>
    <div class="icon-picker" role="radiogroup" aria-label="Icône du serveur">
      <button
        type="button"
        role="radio"
        aria-checked={icon === null}
        class:selected={icon === null}
        title="Initiales du nom"
        onclick={() => (icon = null)}
      >
        {serverInitials(form.label)}
      </button>
      {#each SERVER_ICONS as choice (choice)}
        <button
          type="button"
          role="radio"
          aria-checked={icon === choice}
          class:selected={icon === choice}
          onclick={() => (icon = choice)}
        >
          {choice}
        </button>
      {/each}
    </div>
    <p class="hint">Affichage seulement, enregistré sur ce PC avec le serveur.</p>
  </fieldset>

  <fieldset>
    <legend>Authentification</legend>
    <label class="inline">
      <input type="radio" bind:group={form.authMethod} value="key" /> Clé SSH
    </label>
    <label class="inline">
      <input type="radio" bind:group={form.authMethod} value="password" /> Mot de passe (si le serveur l'accepte)
    </label>

    {#if form.authMethod === "key"}
      <label>
        Clé privée dans {keys.dir ?? "le dossier .ssh"}
        <select bind:value={form.keyPath} required>
          <option value="" disabled>Choisir une clé…</option>
          {#if form.keyPath && !keys.keys.some((k) => k.name === form.keyPath)}
            <option value={form.keyPath}>{form.keyPath} (introuvable dans .ssh)</option>
          {/if}
          {#each keys.keys as key (key.name)}
            <option value={key.name}>{key.name}{key.hasPublicKey ? "" : " (sans .pub)"}</option>
          {/each}
        </select>
      </label>
      {#if keys.keys.length === 0}
        <p class="hint">Aucune clé privée trouvée. Crée-en une avec <code>ssh-keygen -t ed25519</code>.</p>
      {/if}
      <p class="hint">La clé reste dans ce dossier : Pharos n'en garde que le nom.</p>
    {/if}

    <label>
      {secretLabel(form.authMethod)}
      <input
        type="password"
        bind:value={form.secret}
        autocomplete="new-password"
        placeholder={server?.hasSecret ? "Enregistré — laisser vide pour conserver" : ""}
      />
    </label>
    {#if server?.hasSecret}
      <label class="inline">
        <input type="checkbox" bind:checked={form.clearSecret} /> Effacer le secret enregistré
      </label>
    {/if}
    <p class="hint">Stocké dans le coffre du système (Gestionnaire d'identifiants sous Windows, trousseau sous Linux), jamais dans la configuration.</p>
  </fieldset>

  {#if form.username.trim() === "root"}
    <div class="root-warning" role="alert">
      <label class="inline">
        <input
          type="checkbox"
          checked={form.allowRoot}
          onchange={(event) => {
            form.allowRoot = event.currentTarget.checked;
            if (!form.allowRoot) form.skipRootConfirm = false;
          }}
        />
        <strong>Autoriser la connexion root</strong>
      </label>
      <p>
        Clé SSH uniquement, empreinte d'hôte saisie à l'avance, confirmation de 5 secondes à chaque connexion, journal
        d'audit. Aucun mot de passe root n'est enregistré.
      </p>
      {#if form.allowRoot}
        <label class="inline">
          <input type="checkbox" bind:checked={form.skipRootConfirm} />
          Ne plus demander de confirmation root
        </label>
        <p class="hint">
          La clé SSH, l'empreinte épinglée et le journal d'audit restent obligatoires.
        </p>
      {/if}
    </div>
  {/if}

  {#if form.username.trim() !== "root"}
    <label class="inline">
      <input type="checkbox" bind:checked={form.allowWrites} />
      Autoriser l'envoi de fichiers (dans les racines SFTP)
    </label>
    <p class="hint">
      Envoi seulement : ni suppression, ni renommage, ni création de dossier, ni droits. Remplacer un fichier demande
      une confirmation. Après activation, reconnecte le terminal.
    </p>
  {/if}

  <label>
    Keepalive (secondes, 0 = désactivé)
    <input bind:value={form.keepaliveSec} inputmode="numeric" />
  </label>

  <label>
    Empreinte de l'hôte (SHA256, fournie par l'administrateur)
    <input bind:value={form.hostKeyFingerprint} placeholder="SHA256:…" autocomplete="off" spellcheck="false" />
  </label>
  <p class="hint">Vide : elle sera affichée à la première connexion pour confirmation.</p>
  {#if server?.hostKeyFingerprint && fingerprintAfterEdit(server, form) === "" && form.hostKeyFingerprint}
    <p class="hint warn">Hôte ou port modifié : l'empreinte épinglée sera retirée à l'enregistrement.</p>
  {/if}

  <label>
    Label Prometheus
    <input bind:value={form.prometheusLabel} maxlength="128" autocomplete="off" spellcheck="false" />
  </label>
  <p class="hint">Vide : onglet Docker masqué. Sinon, valeur exacte du label <code>instance</code> ou <code>server</code>.</p>

  <label>
    Racines SFTP (lecture seule, une par ligne)
    <textarea bind:value={form.sftpRoots} rows="3" spellcheck="false"></textarea>
  </label>
  <p class="hint">
    <code>~</code> = dossier personnel. Ajouter une racine élargit ce qui est consultable ; <code>/</code> et
    <code>/root</code> sont refusés.
  </p>

  {#if error}
    <p class="form-error" role="alert">{error}</p>
  {/if}

  {#if testResult}
    {#if testResult.ok}
      <p class="form-ok" role="status">Connexion réussie · {testResult.fingerprint}</p>
    {:else if testResult.error?.code === "host_key_unknown" && testResult.error.fingerprint}
      <div class="form-warn" role="alert">
        <p>Empreinte présentée : <code>{testResult.error.fingerprint}</code></p>
        <p>Compare-la avec celle fournie par l'administrateur avant de l'épingler.</p>
        <button type="button" class="btn-secondary" onclick={() => trustFromTest(testResult!.error!.fingerprint!)}>
          Elle correspond : épingler
        </button>
      </div>
    {:else}
      <p class="form-error" role="alert">{testResult.error ? errorText(testResult.error) : ""}</p>
    {/if}
  {/if}

  <div class="actions">
    {#if server}
      <button type="button" class="btn-ghost danger" onclick={remove}>
        {confirmDelete ? "Confirmer la suppression (serveur + secret)" : "Supprimer"}
      </button>
      <button
        type="button"
        class="btn-secondary"
        onclick={testConnection}
        disabled={testing || server.username === "root"}
        title={server.username === "root" ? "Pas de test en root : utilise Connecter" : undefined}
      >
        {testing ? "Test…" : "Tester la connexion"}
      </button>
    {/if}
    <span class="spacer"></span>
    <button type="button" class="btn-ghost" onclick={oncancel}>Fermer</button>
    <button type="submit" class="btn-primary" disabled={saving}>{saving ? "Enregistrement…" : "Enregistrer"}</button>
  </div>
</form>

<style>
  .icon-picker {
    display: flex;
    flex-wrap: wrap;
    gap: 6px;
  }
  .icon-picker button {
    width: 36px;
    height: 36px;
    border: 1px solid var(--border);
    border-radius: 8px;
    background: var(--surface-alt);
    color: var(--text);
    font: inherit;
    font-size: var(--font-size-xl);
    font-weight: 600;
    cursor: pointer;
  }
  .icon-picker button.selected {
    border-color: var(--accent);
    box-shadow: 0 0 0 1px var(--accent);
  }
  .ssh-form {
    display: flex;
    flex: 1 1 auto;
    flex-direction: column;
    gap: 10px;
    width: 100%;
    max-width: 100%;
    min-height: 0;
    padding: 16px 20px;
    overflow: auto;
  }
  h2 {
    margin: 0 0 4px;
    font-size: var(--font-size-xl);
  }
  .grid {
    display: grid;
    /* Four columns when there is room, two or one when the window is narrow. */
    grid-template-columns: repeat(auto-fit, minmax(150px, 1fr));
    gap: 8px;
  }
  label {
    display: flex;
    flex-direction: column;
    gap: 4px;
    min-width: 0;
    font-weight: 600;
  }
  label.inline {
    flex-direction: row;
    align-items: center;
    font-weight: normal;
  }
  input:not([type="radio"]):not([type="checkbox"]),
  textarea,
  select {
    width: 100%;
    min-width: 0;
    font: inherit;
    padding: 6px 8px;
    border: 1px solid var(--border-strong);
    border-radius: 6px;
    background: var(--surface);
    color: var(--text);
  }
  fieldset {
    display: flex;
    flex-direction: column;
    gap: 8px;
    border: 1px solid var(--border);
    border-radius: 8px;
    padding: 10px 12px;
  }
  .hint {
    margin: 0;
    color: var(--muted);
    font-size: var(--font-size-sm);
  }
  .root-warning {
    border: 2px solid var(--crit);
    border-radius: 8px;
    padding: 8px 12px;
  }
  .root-warning p {
    margin: 6px 0 0;
  }
  .hint.warn {
    color: var(--warn);
  }
  .form-error {
    margin: 0;
    color: var(--crit);
  }
  .form-ok {
    margin: 0;
    color: var(--ok);
  }
  .form-warn {
    border: 1px solid var(--warn);
    border-radius: 8px;
    padding: 8px 12px;
  }
  .form-warn p {
    margin: 0 0 6px;
  }
  .actions {
    display: flex;
    flex-wrap: wrap;
    gap: 8px;
    align-items: center;
  }
  .spacer {
    flex: 1 1 auto;
  }
  @media (max-width: 720px) {
    .ssh-form {
      padding: 12px;
    }
  }
</style>
