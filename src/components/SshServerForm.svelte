<script lang="ts">
  import { errorText } from "../lib/errors";
  import { notify } from "../lib/toasts";
  import { onMount, tick } from "svelte";
  import {
    emptyForm,
    fingerprintAfterEdit,
    formFromServer,
    jumpCandidates,
    moveJump,
    formToInput,
    secretLabel,
    sshApi,
    sshChangeAlert,
    sshChangeSummary,
    validateForm,
    type ServerForm,
    type SshKeyListing,
    type SshTestResult,
  } from "../lib/ssh";
  import type { AppConfig, SshServerConfig } from "../lib/types";
  import { SERVER_ICONS, readServerIcons, saveServerIcon, serverInitials, type ServerIcon } from "../lib/server-icons";
  import { t } from "../lib/locale";
  import { serverForNode } from "../lib/widget";

  interface Props {
    server: SshServerConfig | null;
    /** All saved servers, to build the jump chain. */
    servers?: SshServerConfig[];
    onsaved: (config: AppConfig, serverId: string | null) => void;
    oncancel: () => void;
    /** Nodes of the current snapshot, offered as probe values. */
    probeNodes?: { instance: string; hostname?: string; label: string }[];
  }

  let { server, servers = [], onsaved, oncancel, probeNodes = [] }: Props = $props();

  let form = $state<ServerForm>(emptyForm());

  // Nodes the collector knows, to pick the probe and show which one the sheet points at.
  const probeOptions = $derived([...new Set(probeNodes.flatMap((n) => [n.hostname, n.instance]).filter((v): v is string => !!v))]);
  const probeMatch = $derived(
    form.prometheusLabel.trim() ? probeNodes.find((n) => serverForNode([{ prometheusLabel: form.prometheusLabel }], n)) : undefined,
  );
  let keys = $state<SshKeyListing>({ dir: null, keys: [] });
  let editor: HTMLFormElement;
  let dirty = $state(false);
  let problem = $state<ReturnType<typeof validateForm>>(null);

  const jumpOptions = $derived(jumpCandidates(servers, form.id, form.jumpServerIds));
  const jumpLabel = (id: string) => servers.find((s) => s.id === id)?.label ?? id;
  const jumpUnpinned = (id: string) => !servers.find((s) => s.id === id)?.hostKeyFingerprint;

  function setJumps(chain: string[]) {
    form.jumpServerIds = chain;
    dirty = true;
  }

  export function hasChanges() {
    return dirty;
  }

  function validation(field: keyof ServerForm) {
    return problem?.field === field ? { "aria-invalid": true, "aria-describedby": "ssh-validation" } : {};
  }

  let saving = $state(false);
  let testing = $state(false);
  let testResult = $state<SshTestResult | null>(null);
  let confirmDelete = $state(false);
  let icon = $state<ServerIcon | null>(null);

  const formChangeAlert = $derived.by(() => {
    if (!server || form.host.trim() !== server.host) return null;
    const port = Number(form.port);
    if (!Number.isInteger(port) || port < 1 || port > 65535) return null;
    const fp = fingerprintAfterEdit(server, form).trim() || null;
    return sshChangeAlert({
      port,
      hostKeyFingerprint: fp,
      lastKnownPort: server.lastKnownPort,
      lastKnownFingerprint: server.lastKnownFingerprint,
    });
  });

  $effect(() => {
    form = server ? formFromServer(server) : emptyForm();
    icon = server ? (readServerIcons()[server.id] ?? null) : null;
    testResult = null;
    problem = null;
    dirty = false;
    confirmDelete = false;
  });

  onMount(async () => {
    keys = await sshApi.listKeys().catch(() => ({ dir: null, keys: [] }));
  });

  async function save() {
    problem = validateForm(form);
    if (problem) {
      await tick();
      editor.querySelector<HTMLElement>('[aria-invalid="true"]')?.focus();
      return;
    }
    saving = true;
    try {
      const config = await sshApi.upsert(
        formToInput({ ...form, hostKeyFingerprint: fingerprintAfterEdit(server, form) }),
      );
      const saved = config.sshServers.find((s) => s.id === form.id) ?? config.sshServers.at(-1) ?? null;
      form.secret = "";
      if (saved) saveServerIcon(saved.id, icon);
      dirty = false;
      notify("success", t("settings.general.saved"));
      onsaved(config, saved?.id ?? null);
    } catch (err) {
      notify("error", errorText(err));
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
      notify("error", errorText(err));
    } finally {
      testing = false;
    }
  }

  async function trustFromTest(fingerprint: string) {
    if (!server) return;
    try {
      const config = await sshApi.trust(server.id, fingerprint);
      onsaved(config, server.id);
      testResult = null;
    } catch (err) {
      notify("error", errorText(err));
    }
  }

  async function remove() {
    if (!server) return;
    if (!confirmDelete) {
      confirmDelete = true;
      return;
    }
    try {
      const config = await sshApi.remove(server.id);
      saveServerIcon(server.id, null);
      onsaved(config, null);
    } catch (err) {
      notify("error", errorText(err));
    }
  }
</script>

{#snippet fieldError(field: keyof ServerForm)}
  {#if problem?.field === field}
    <span class="form-error" id="ssh-validation" role="alert">{problem.message}</span>
  {/if}
{/snippet}

<form
  bind:this={editor}
  novalidate
  oninput={() => { dirty = true; problem = null; }}
  class="ssh-form"
  onsubmit={(e) => {
    e.preventDefault();
    void save();
  }}
>
  <h2>{server ? t("servers.editTitle", { label: server.label }) : t("servers.newTitle")}</h2>

  <div class="grid">
    <label>
      {t("servers.name")}
      <input bind:value={form.label} {...validation("label")} placeholder="Zephyr" maxlength="64" required />
      {@render fieldError("label")}
    </label>
    <label>
      {t("servers.host")}
      <input bind:value={form.host} {...validation("host")} placeholder="203.0.113.10" required />
      {@render fieldError("host")}
    </label>
    <label>
      {t("servers.port")}
      <input bind:value={form.port} {...validation("port")} inputmode="numeric" required />
      {@render fieldError("port")}
    </label>
    <label>
      {t("servers.username")}
      <input bind:value={form.username} {...validation("username")} placeholder="deploy" autocomplete="off" required />
      {@render fieldError("username")}
    </label>
  </div>

  <fieldset>
    <legend>{t("servers.sidebarIconLegend")}</legend>
    <div class="icon-picker" role="radiogroup" aria-label={t("servers.serverIconAria")}>
      <button
        type="button"
        role="radio"
        aria-checked={icon === null}
        class:selected={icon === null}
        title={t("servers.initialsTitle")}
        onclick={() => { icon = null; dirty = true; }}
      >
        {serverInitials(form.label)}
      </button>
      {#each SERVER_ICONS as choice (choice)}
        <button
          type="button"
          role="radio"
          aria-checked={icon === choice}
          class:selected={icon === choice}
          onclick={() => { icon = choice; dirty = true; }}
        >
          {choice}
        </button>
      {/each}
    </div>
    <p class="hint">{t("servers.sidebarIconHint")}</p>
  </fieldset>

  <fieldset>
    <legend>{t("servers.authLegend")}</legend>
    <label class="inline">
      <input type="radio" bind:group={form.authMethod} value="key" {...validation("authMethod")} /> {t("servers.authKey")}
    </label>
    {@render fieldError("authMethod")}
    <label class="inline">
      <input type="radio" bind:group={form.authMethod} value="password" /> {t("servers.authPassword")}
    </label>

    {#if form.authMethod === "key"}
      <label>
        {t("servers.privateKeyIn", { dir: keys.dir ?? t("servers.sshFolderFallback") })}
        <select bind:value={form.keyPath} {...validation("keyPath")} required>
          <option value="" disabled>{t("servers.chooseKey")}</option>
          {#if form.keyPath && !keys.keys.some((k) => k.name === form.keyPath)}
            <option value={form.keyPath}>{t("servers.keyMissing", { name: form.keyPath })}</option>
          {/if}
          {#each keys.keys as key (key.name)}
            <option value={key.name}>{key.hasPublicKey ? key.name : t("servers.keyNoPub", { name: key.name })}</option>
          {/each}
        </select>
        {@render fieldError("keyPath")}
      </label>
      {#if keys.keys.length === 0}
        <p class="hint">{t("servers.noKeyFoundBefore")}<code>ssh-keygen -t ed25519</code>{t("servers.noKeyFoundAfter")}</p>
      {/if}
      <p class="hint">{t("servers.keyStaysInFolder")}</p>
    {/if}

    <label>
      {secretLabel(form.authMethod)}
      <input
        type="password"
        bind:value={form.secret}
        autocomplete="new-password"
        placeholder={server?.hasSecret ? t("servers.secretStoredPlaceholder") : ""}
      />
    </label>
    {#if server?.hasSecret}
      <label class="inline">
        <input type="checkbox" bind:checked={form.clearSecret} /> {t("servers.clearSecret")}
      </label>
    {/if}
    <p class="hint">{t("servers.secretVaultHint")}</p>
  </fieldset>

  {#if form.username.trim() === "root"}
    <div class="root-warning" role="alert">
      <label class="inline">
        <input
          type="checkbox"
          checked={form.allowRoot} {...validation("allowRoot")}
          onchange={(event) => {
            form.allowRoot = event.currentTarget.checked;
            if (!form.allowRoot) form.skipRootConfirm = false;
          }}
        />
        <strong>{t("servers.allowRoot")}</strong>
      </label>
        {@render fieldError("allowRoot")}
      <p>{t("servers.allowRootHint")}</p>
      {#if form.allowRoot}
        <label class="inline">
          <input type="checkbox" bind:checked={form.skipRootConfirm} />
          {t("servers.skipRootConfirm")}
        </label>
        <p class="hint">{t("servers.skipRootConfirmHint")}</p>
      {/if}
    </div>
  {/if}

  {#if form.username.trim() !== "root"}
    <label class="inline">
      <input type="checkbox" bind:checked={form.allowWrites} />
      {t("servers.allowWrites")}
    </label>
    <p class="hint">{t("servers.allowWritesHint")}</p>
  {/if}

  <label>
    {t("servers.keepalive")}
    <input bind:value={form.keepaliveSec} {...validation("keepaliveSec")} inputmode="numeric" />
    {@render fieldError("keepaliveSec")}
  </label>

  <label>
    {t("servers.hostKeyFingerprint")}
    <input bind:value={form.hostKeyFingerprint} {...validation("hostKeyFingerprint")} placeholder="SHA256:…" autocomplete="off" spellcheck="false" />
    {@render fieldError("hostKeyFingerprint")}
  </label>
  <p class="hint">{t("servers.hostKeyEmptyHint")}</p>
  {#if server?.hostKeyFingerprint && fingerprintAfterEdit(server, form) === "" && form.hostKeyFingerprint}
    <p class="hint warn">{t("servers.hostKeyDropWarn")}</p>
  {/if}
  {#if formChangeAlert}
    <div class="form-warn" role="status">
      <p>{t("sshChange.formNotice", { summary: sshChangeSummary(formChangeAlert) })}</p>
      {#if formChangeAlert.keyChange}
        <p class="hint">{t("sshChange.previousFingerprint")} <code>{formChangeAlert.keyChange.previous}</code></p>
      {/if}
    </div>
  {/if}

  <fieldset>
    <legend>{t("servers.jumpLegend")}</legend>
    {#if form.jumpServerIds.length === 0}
      <p class="hint">{t("servers.jumpNone")}</p>
    {:else}
      <ol class="jump-chain">
        {#each form.jumpServerIds as id, index (id)}
          <li>
            <span class="jump-name">{jumpLabel(id)}</span>
            {#if jumpUnpinned(id)}<span class="hint warn">{t("servers.jumpNoPin")}</span>{/if}
            <button type="button" class="btn-ghost" disabled={index === 0} aria-label={t("servers.jumpUp", { label: jumpLabel(id) })} title={t("servers.jumpUp", { label: jumpLabel(id) })} onclick={() => setJumps(moveJump(form.jumpServerIds, index, -1))}>↑</button>
            <button type="button" class="btn-ghost" disabled={index === form.jumpServerIds.length - 1} aria-label={t("servers.jumpDown", { label: jumpLabel(id) })} title={t("servers.jumpDown", { label: jumpLabel(id) })} onclick={() => setJumps(moveJump(form.jumpServerIds, index, 1))}>↓</button>
            <button type="button" class="btn-ghost danger" aria-label={t("servers.jumpRemove", { label: jumpLabel(id) })} title={t("servers.jumpRemove", { label: jumpLabel(id) })} onclick={() => setJumps(form.jumpServerIds.filter((j) => j !== id))}>✕</button>
          </li>
        {/each}
      </ol>
    {/if}
    {#if jumpOptions.length > 0}
      <label>
        {t("servers.jumpAdd")}
        <select
          value=""
          onchange={(event) => {
            const id = event.currentTarget.value;
            event.currentTarget.value = "";
            if (id) setJumps([...form.jumpServerIds, id]);
          }}
        >
          <option value="" disabled>{t("servers.jumpChoose")}</option>
          {#each jumpOptions as option (option.id)}
            <option value={option.id}>{option.label} ({option.username}@{option.host})</option>
          {/each}
        </select>
      </label>
    {/if}
    <p class="hint">{t("servers.jumpHint")}</p>
  </fieldset>

  <label>
    {t("servers.prometheusLabel")}
    <input bind:value={form.prometheusLabel} {...validation("prometheusLabel")} list="ssh-probe-options" maxlength="128" autocomplete="off" spellcheck="false" />
    <datalist id="ssh-probe-options">
      {#each probeOptions as option (option)}<option value={option}></option>{/each}
    </datalist>
    {@render fieldError("prometheusLabel")}
  </label>
  <p class="hint">
    {#if probeMatch}{t("servers.probeLinked", { name: probeMatch.label })}{:else if form.prometheusLabel.trim() && probeNodes.length > 0}{t("servers.probeUnknown")}{/if}
    {t("servers.prometheusHintBefore")}<code>instance</code>{t("servers.prometheusHintMiddle")}<code>server</code>{t("servers.prometheusHintAfter")}
  </p>

  <label>
    {t("servers.sftpRoots")}
    <textarea bind:value={form.sftpRoots} {...validation("sftpRoots")} rows="3" spellcheck="false"></textarea>
    {@render fieldError("sftpRoots")}
  </label>
  <p class="hint">
    <code>~</code>{t("servers.sftpRootsHintBefore")}<code>/</code>{t("servers.sftpRootsHintMiddle")}<code>/root</code>{t("servers.sftpRootsHintAfter")}
  </p>

  {#if testResult}
    {#if testResult.ok}
      <p class="form-ok" role="status">{t("servers.testOk", { fingerprint: testResult.fingerprint ?? "" })}</p>
    {:else if testResult.error?.code === "host_key_unknown" && testResult.error.fingerprint}
      <div class="form-warn" role="alert">
        <p>{t("servers.testFingerprintPresented")} <code>{testResult.error.fingerprint}</code></p>
        <p>{t("servers.testFingerprintHint")}</p>
        <button type="button" class="btn-secondary" onclick={() => trustFromTest(testResult!.error!.fingerprint!)}>
          {t("servers.testFingerprintTrust")}
        </button>
      </div>
    {:else if testResult.error?.code === "host_key_mismatch"}
      <div class="form-error-box" role="alert">
        <strong>{t("sshChange.keyMismatchTitle")}</strong>
        {#if testResult.error.expected}
          <p>{t("sshChange.expectedFingerprint")} <code>{testResult.error.expected}</code></p>
        {/if}
        {#if testResult.error.fingerprint}
          <p>{t("sshChange.receivedFingerprint")} <code>{testResult.error.fingerprint}</code></p>
        {/if}
        <p>{t("terminal.hostKeyMismatchHint")}</p>
      </div>
    {:else}
      <p class="form-error" role="alert">{testResult.error ? errorText(testResult.error) : ""}</p>
    {/if}
  {/if}

  <div class="actions">
    {#if server}
      <button type="button" class="btn-ghost danger" onclick={remove}>
        {confirmDelete ? t("servers.confirmDelete") : t("common.delete")}
      </button>
      <button
        type="button"
        class="btn-secondary"
        onclick={testConnection}
        disabled={testing || server.username === "root"}
        title={server.username === "root" ? t("servers.noRootTestTitle") : undefined}
      >
        {testing ? t("servers.testing") : t("servers.testConnection")}
      </button>
    {/if}
    <span class="spacer"></span>
    <button type="button" class="btn-ghost" onclick={oncancel}>{t("common.close")}</button>
    <button type="submit" class="btn-primary" disabled={saving}>{saving ? t("common.saving") : t("common.save")}</button>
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
    border-radius: var(--radius-lg);
    background: var(--surface-alt);
    color: var(--text);
    font: inherit;
    font-size: var(--font-size-xl);
    font-weight: 600;
    cursor: pointer;
    transition: border-color var(--motion-fast) ease-out, background-color var(--motion-fast) ease-out;
  }
  .icon-picker button:hover {
    border-color: var(--border-strong);
    background: var(--surface-hover);
  }
  .icon-picker button.selected {
    border-color: var(--accent);
    background: color-mix(in srgb, var(--accent) 10%, var(--surface));
    box-shadow: 0 0 0 1px var(--accent);
  }
  .ssh-form {
    display: flex;
    flex: 1 1 auto;
    flex-direction: column;
    gap: 12px;
    width: 100%;
    max-width: 100%;
    min-height: 0;
    padding: 16px 20px 24px;
    overflow: auto;
  }
  .ssh-form > * {
    width: 100%;
    max-width: 820px;
  }
  h2 {
    margin: 0 0 4px;
    font-size: var(--font-size-2xl);
    font-weight: 700;
    letter-spacing: -0.02em;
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
    border-radius: var(--radius-md);
    background: var(--surface);
    color: var(--text);
  }
  fieldset {
    display: flex;
    flex-direction: column;
    gap: 8px;
    border: 1px solid var(--border);
    border-radius: var(--radius-xl);
    box-shadow: var(--shadow-md);
    background: var(--surface);
    padding: 14px 16px;
  }
  legend {
    float: left;
    width: 100%;
    padding: 0;
    margin: 0 0 6px;
    font-weight: 650;
    color: var(--text);
  }
  legend + :global(*) {
    clear: both;
  }
  .hint {
    margin: 0;
    color: var(--muted);
    font-size: var(--font-size-sm);
  }
  .root-warning {
    border: 2px solid var(--crit);
    border-radius: var(--radius-xl);
    background: color-mix(in srgb, var(--crit) 8%, var(--surface));
    padding: 10px 14px;
  }
  .root-warning p {
    margin: 6px 0 0;
  }
  .hint.warn {
    color: var(--warn);
  }
  [aria-invalid="true"] { border-color: var(--crit); }
  .form-error {
    margin: 0;
    color: var(--crit);
  }
  .form-error-box {
    border: 1px solid var(--crit);
    border-radius: var(--radius-xl);
    background: color-mix(in srgb, var(--crit) 8%, var(--surface));
    padding: 10px 14px;
    display: grid;
    gap: 4px;
  }
  .form-error-box strong {
    color: var(--crit);
  }
  .form-error-box p {
    margin: 0;
  }
  .form-error-box code,
  .form-warn code {
    font-family: var(--font-mono);
    word-break: break-all;
  }
  .form-ok {
    margin: 0;
    color: var(--ok);
  }
  .form-warn {
    border: 1px solid var(--warn);
    border-radius: var(--radius-xl);
    background: color-mix(in srgb, var(--warn) 8%, var(--surface));
    padding: 10px 14px;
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
  .jump-chain {
    display: grid;
    gap: 4px;
    margin: 0;
    padding-left: 20px;
  }
  .jump-chain li {
    display: flex;
    flex-wrap: wrap;
    gap: 6px;
    align-items: center;
  }
  .jump-name {
    font-weight: 600;
  }
</style>
