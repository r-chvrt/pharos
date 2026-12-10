<script lang="ts">
  import { errorText } from "../lib/errors";
  import { untrack } from "svelte";
  import { mergeDiscoveredNodes } from "../lib/discovery";
  import {
    deleteSource,
    getAutostart,
    resetWidgetPosition,
    saveGeneralSettings,
    saveLanguage,
    saveWidgetSettings,
    setAutostart,
    testSource,
    upsertSource,
  } from "../lib/backend";
  import { collectSelectableWidgetNodes, nodeAlertsOn, serverForNode, withNodeAlerts } from "../lib/widget";
  import { MAX_TRANSFER_CONCURRENCY, sshApi } from "../lib/ssh";
  import { dockerAllowRootPatch } from "../lib/docker-ssh";
  import { readServerIcons, serverInitials, SERVER_ICONS_EVENT } from "../lib/server-icons";
  import AppearanceSettings from "./AppearanceSettings.svelte";
  import AppLockSettings from "./AppLockSettings.svelte";
  import SettingsImportExport from "./SettingsImportExport.svelte";
  import SshConfigImport from "./SshConfigImport.svelte";
  import TerminalSettings from "./TerminalSettings.svelte";
  import UpdateCheckSettings from "./UpdateCheckSettings.svelte";
  import { t, tn } from "../lib/locale";
  import type { MessageKey } from "../lib/i18n";
  import type {
    AppConfig,
    AuthType,
    FleetSnapshot,
    Language,
    NodeDisplayConfig,
    SshServerConfig,
    SourceConfig,
    SourceTestResult,
    TimeRange,
    WidgetConfig,
    WidgetMode,
  } from "../lib/types";

  interface Props {
    config: AppConfig;
    snapshot: FleetSnapshot | null;
    onConfigSaved: (next: AppConfig) => void;
    /** Notifies the host window when the user explicitly saves the root Docker switch. */
    onDockerRootConfirmed?: (allowed: boolean) => void;
    /** Opens the SSH server form; null creates a new server. */
    onEditServer: (server: SshServerConfig | null) => void;
  }

  let { config, snapshot, onConfigSaved, onDockerRootConfirmed, onEditServer }: Props = $props();

  // General (language, look, security, backup) first; then what Pharos watches and connects to.
  const CATEGORIES: readonly { id: "general" | "servers" | "monitoring" | "terminal"; labelKey: MessageKey }[] = [
    { id: "general", labelKey: "settings.tabs.general" },
    { id: "servers", labelKey: "settings.tabs.servers" },
    { id: "monitoring", labelKey: "settings.tabs.monitoring" },
    { id: "terminal", labelKey: "settings.tabs.terminal" },
  ];
  type Category = (typeof CATEGORIES)[number]["id"];

  // Without a metrics source, Pharos shows nothing: open on the sources first.
  let category = $state<Category>(untrack(() => (config.sources.length === 0 ? "monitoring" : "servers")));
  let icons = $state(readServerIcons());
  let transferNotice = $state<string | null>(null);

  $effect(() => {
    const refresh = () => (icons = readServerIcons());
    window.addEventListener(SERVER_ICONS_EVENT, refresh);
    return () => window.removeEventListener(SERVER_ICONS_EVENT, refresh);
  });

  async function setConcurrency(value: number) {
    transferNotice = null;
    try {
      onConfigSaved(await sshApi.setTransferConcurrency(value));
    } catch (err) {
      transferNotice = errorText(err);
    }
  }

  function selectCategory(next: Category) {
    category = next;
  }

  function onCategoryKey(event: KeyboardEvent, index: number) {
    const step = event.key === "ArrowRight" ? 1 : event.key === "ArrowLeft" ? -1 : 0;
    if (!step) return;
    event.preventDefault();
    const next = CATEGORIES[(index + step + CATEGORIES.length) % CATEGORIES.length];
    category = next.id;
    document.getElementById(`settings-tab-${next.id}`)?.focus();
  }

  let editingId = $state<string | null>(null);
  let editingOrigUrl = $state("");
  let editingOrigAuthType = $state<AuthType>("none");
  let formName = $state("");
  let formUrl = $state("");
  let formEnabled = $state(true);
  let formAuthType = $state<AuthType>("none");
  let formUsername = $state("");
  let formSecret = $state("");
  let formClearSecret = $state(false);
  let formHasSecret = $state(false);
  let formNodes = $state<NodeDisplayConfig[]>([]);

  const canKeepStoredSecret = $derived(
    formHasSecret &&
      editingId !== null &&
      formUrl.trim().replace(/\/+$/, "") === editingOrigUrl &&
      formAuthType === editingOrigAuthType,
  );

  let testing = $state(false);
  let savingSource = $state(false);
  let testResult = $state<SourceTestResult | null>(null);
  let sourceError = $state<string | null>(null);

  let refreshSec = $state(15);
  let defaultRange = $state<TimeRange>("1h");
  let cpuWarn = $state(75);
  let cpuCrit = $state(90);
  let memWarn = $state(80);
  let memCrit = $state(92);
  let diskWarn = $state(80);
  let diskCrit = $state(90);
  let dockerAllowRoot = $state(false);
  let dockerAllowRootTouched = $state(false);
  let multiExecAllowRoot = $state(false);
  let multiExecAllowRootTouched = $state(false);
  let autostart = $state(false);
  let savingMonitoring = $state(false);
  let monitoringNotice = $state<string | null>(null);
  let savingSecurity = $state(false);
  let securityNotice = $state<string | null>(null);
  let generalNotice = $state<string | null>(null);
  let nodesNotice = $state<string | null>(null);
  let widgetNotice = $state<string | null>(null);

  const selectableWidgetNodes = $derived(collectSelectableWidgetNodes(config, snapshot));
  const multipleSources = $derived(config.sources.filter((s) => s.enabled).length > 1);

  async function updateWidget(patch: Partial<WidgetConfig>) {
    widgetNotice = null;
    try {
      const nextCfg = await saveWidgetSettings({
        ...config.widget,
        ...patch,
      });
      onConfigSaved(nextCfg);
    } catch (err) {
      widgetNotice = errorText(err);
    }
  }

  function isWidgetNodeChecked(key: string): boolean {
    if (config.widget.selectedNodes === null) return true;
    return config.widget.selectedNodes.includes(key);
  }

  async function toggleWidgetNode(key: string, checked: boolean) {
    const allKeys = selectableWidgetNodes.map((n) => n.key);
    // eslint-disable-next-line svelte/prefer-svelte-reactivity -- local temporary
    const currentSet = new Set(
      config.widget.selectedNodes === null ? allKeys : config.widget.selectedNodes,
    );
    if (checked) {
      currentSet.add(key);
    } else {
      currentSet.delete(key);
    }
    const ordered = allKeys.filter((k) => currentSet.has(k));
    for (const k of currentSet) {
      if (!ordered.includes(k)) ordered.push(k);
    }
    await updateWidget({ selectedNodes: ordered });
  }

  async function handleResetWidgetPosition() {
    widgetNotice = null;
    try {
      const nextCfg = await resetWidgetPosition();
      onConfigSaved(nextCfg);
      widgetNotice = t("settings.widget.positionReset");
    } catch (err) {
      widgetNotice = errorText(err);
    }
  }

  $effect(() => {
    refreshSec = config.refreshIntervalSec;
    defaultRange = config.timeRange;
    cpuWarn = config.thresholds.cpuWarn;
    cpuCrit = config.thresholds.cpuCrit;
    memWarn = config.thresholds.memoryWarn;
    memCrit = config.thresholds.memoryCrit;
    diskWarn = config.thresholds.diskWarn;
    diskCrit = config.thresholds.diskCrit;
    dockerAllowRoot = config.dockerAllowRoot ?? false;
    dockerAllowRootTouched = false;
    multiExecAllowRoot = config.multiExecAllowRoot ?? false;
    multiExecAllowRootTouched = false;
  });

  $effect(() => {
    void getAutostart()
      .then((val) => {
        autostart = val;
      })
      .catch(() => {});
  });

  function startNewSource() {
    editingId = null;
    editingOrigUrl = "";
    editingOrigAuthType = "none";
    formName = "";
    formUrl = "http://";
    formEnabled = true;
    formAuthType = "none";
    formUsername = "";
    formSecret = "";
    formClearSecret = false;
    formHasSecret = false;
    formNodes = [];
    testResult = null;
    sourceError = null;
  }

  function startEditSource(src: SourceConfig) {
    editingId = src.id;
    editingOrigUrl = src.url;
    editingOrigAuthType = src.authType;
    formName = src.name;
    formUrl = src.url;
    formEnabled = src.enabled;
    formAuthType = src.authType;
    formUsername = src.username ?? "";
    formSecret = "";
    formClearSecret = false;
    formHasSecret = src.hasSecret;
    formNodes = src.nodes.map((n) => ({ ...n }));
    testResult = null;
    sourceError = null;
  }

  async function handleTest() {
    testing = true;
    sourceError = null;
    testResult = null;
    try {
      const res = await testSource({
        sourceId: editingId,
        url: formUrl,
        authType: formAuthType,
        username: formAuthType === "basic" ? formUsername : null,
        secret: formSecret.trim() ? formSecret : null,
      });
      testResult = res;
      if (res.ok) {
        formUrl = res.normalizedUrl;
        formNodes = mergeDiscoveredNodes(formNodes, res.nodes);
      }
    } catch (err) {
      sourceError = errorText(err);
    } finally {
      testing = false;
    }
  }

  async function handleSaveSource(event: SubmitEvent) {
    event.preventDefault();
    savingSource = true;
    sourceError = null;
    try {
      const nextCfg = await upsertSource({
        id: editingId,
        name: formName,
        url: formUrl,
        enabled: formEnabled,
        authType: formAuthType,
        username: formAuthType === "basic" ? formUsername : null,
        secret: formSecret.trim() ? formSecret : null,
        clearSecret: canKeepStoredSecret && formClearSecret,
        nodes: formNodes,
      });
      onConfigSaved(nextCfg);
      startNewSource();
    } catch (err) {
      sourceError = errorText(err);
    } finally {
      savingSource = false;
    }
  }

  async function handleToggleSource(src: SourceConfig) {
    try {
      const nextCfg = await upsertSource({
        id: src.id,
        name: src.name,
        url: src.url,
        enabled: !src.enabled,
        authType: src.authType,
        username: src.username,
        secret: null,
        clearSecret: false,
        nodes: src.nodes,
      });
      onConfigSaved(nextCfg);
    } catch (err) {
      sourceError = errorText(err);
    }
  }

  async function handleDeleteSource(sourceId: string) {
    try {
      const nextCfg = await deleteSource(sourceId);
      onConfigSaved(nextCfg);
      if (editingId === sourceId) {
        startNewSource();
      }
    } catch (err) {
      sourceError = errorText(err);
    }
  }

  async function handleLanguageChange(event: Event) {
    const language = (event.currentTarget as HTMLSelectElement).value as Language;
    generalNotice = null;
    try {
      onConfigSaved(await saveLanguage(language));
    } catch (err) {
      generalNotice = t("language.saveFailed", {
        error: errorText(err),
      });
    }
  }

  async function handleToggleAutostart(event: Event) {
    const checked = (event.currentTarget as HTMLInputElement).checked;
    try {
      autostart = await setAutostart(checked);
    } catch (err) {
      generalNotice = errorText(err);
    }
  }

  /** Monitoring: collection and alert thresholds. */
  async function handleSaveMonitoring(event: SubmitEvent) {
    event.preventDefault();
    savingMonitoring = true;
    monitoringNotice = null;
    try {
      onConfigSaved(
        await saveGeneralSettings({
          refreshIntervalSec: Number(refreshSec),
          timeRange: defaultRange,
          thresholds: {
            cpuWarn: Number(cpuWarn),
            cpuCrit: Number(cpuCrit),
            memoryWarn: Number(memWarn),
            memoryCrit: Number(memCrit),
            diskWarn: Number(diskWarn),
            diskCrit: Number(diskCrit),
          },
        }),
      );
      monitoringNotice = t("settings.general.saved");
    } catch (err) {
      monitoringNotice = errorText(err);
    } finally {
      savingMonitoring = false;
    }
  }

  /** Security: the root switches only, sent when touched; the rest is resent as saved. */
  async function handleSaveSecurity(event: SubmitEvent) {
    event.preventDefault();
    savingSecurity = true;
    securityNotice = null;
    const dockerRootPatch = dockerAllowRootPatch(dockerAllowRoot, dockerAllowRootTouched);
    const multiExecRootPatch = dockerAllowRootPatch(multiExecAllowRoot, multiExecAllowRootTouched);
    try {
      const nextCfg = await saveGeneralSettings({
        refreshIntervalSec: config.refreshIntervalSec,
        timeRange: config.timeRange,
        thresholds: config.thresholds,
        ...(dockerRootPatch !== undefined ? { dockerAllowRoot: dockerRootPatch } : {}),
        ...(multiExecRootPatch !== undefined ? { multiExecAllowRoot: multiExecRootPatch } : {}),
      });
      multiExecAllowRootTouched = false;
      onConfigSaved(nextCfg);
      if (dockerRootPatch !== undefined) {
        onDockerRootConfirmed?.(nextCfg.dockerAllowRoot);
        dockerAllowRootTouched = false;
      }
      securityNotice = t("settings.general.saved");
    } catch (err) {
      securityNotice = errorText(err);
    } finally {
      savingSecurity = false;
    }
  }

  /** Alerts per node, saved in its source (stored secret kept: same URL and auth). */
  async function setNodeAlerts(sourceId: string, instance: string, alerts: boolean) {
    nodesNotice = null;
    const src = config.sources.find((s) => s.id === sourceId);
    if (!src) return;
    try {
      onConfigSaved(
        await upsertSource({
          id: src.id,
          name: src.name,
          url: src.url,
          enabled: src.enabled,
          authType: src.authType,
          username: src.username,
          secret: null,
          clearSecret: false,
          nodes: withNodeAlerts(src.nodes, instance, alerts),
        }),
      );
    } catch (err) {
      nodesNotice = errorText(err);
    }
  }

</script>

<section class="settings-view" aria-label={t("settings.viewAria")}>
  <div class="category-tabs" role="tablist" aria-label={t("settings.categoriesAria")}>
    {#each CATEGORIES as item, index (item.id)}
      <button
        type="button"
        role="tab"
        id={`settings-tab-${item.id}`}
        aria-selected={category === item.id}
        aria-controls="settings-category"
        tabindex={category === item.id ? 0 : -1}
        class:active={category === item.id}
        onclick={() => selectCategory(item.id)}
        onkeydown={(e) => onCategoryKey(e, index)}
      >
        {t(item.labelKey)}
      </button>
    {/each}
  </div>

  <div id="settings-category" class="category-body" role="tabpanel" aria-labelledby={`settings-tab-${category}`}>
  {#if category === "servers"}
  <div class="section-block">
    <div class="section-head">
      <h2>{t("settings.servers.title")}</h2>
      <button type="button" class="btn-ghost" onclick={() => onEditServer(null)}>{t("settings.servers.addButton")}</button>
    </div>
    {#if config.sshServers.length === 0}
      <p class="hint">{t("settings.servers.empty")}</p>
    {:else}
      <ul class="source-list">
        {#each config.sshServers as server (server.id)}
          <li class="source-item">
            <span class="server-row">
              <span class="server-icon" aria-hidden="true">{icons[server.id] ?? serverInitials(server.label)}</span>
              <span class="source-info">
                <strong>{server.label}</strong>
                <small>{server.username}@{server.host}:{server.port}</small>
              </span>
            </span>
            <div class="source-actions">
              <button type="button" class="btn-ghost" onclick={() => onEditServer(server)}>{t("common.edit")}</button>
            </div>
          </li>
        {/each}
      </ul>
    {/if}
    <p class="hint">{t("settings.servers.hint")}</p>
    <SshConfigImport existingServers={config.sshServers} onImported={onConfigSaved} />
  </div>
  {:else if category === "monitoring"}
  <div class="section-block">
    <div class="section-head">
      <h2>{t("settings.monitoring.collectorTitle")}</h2>
      <button type="button" class="btn-ghost" onclick={startNewSource}>{t("settings.sources.newButton")}</button>
    </div>

    <p class="hint">{t("settings.monitoring.collectorHint")}</p>
    {#if config.sources.length === 0}
      <p class="hint">{t("settings.sources.empty")}</p>
    {:else}
      <ul class="source-list">
        {#each config.sources as src (src.id)}
          <li class="source-item">
            <label class="source-toggle">
              <input
                type="checkbox"
                checked={src.enabled}
                onchange={() => handleToggleSource(src)}
              />
              <span class="source-info">
                <strong>{src.name}</strong>
                <small>{src.url}</small>
              </span>
            </label>
            <div class="source-actions">
              <button type="button" class="btn-ghost" onclick={() => startEditSource(src)}>
                {t("settings.sources.editShort")}
              </button>
              <button
                type="button"
                class="btn-ghost danger"
                onclick={() => handleDeleteSource(src.id)}
                aria-label={t("settings.sources.deleteAria", { name: src.name })}
              >
                {t("settings.sources.deleteShort")}
              </button>
            </div>
          </li>
        {/each}
      </ul>
    {/if}

    <form class="source-form" onsubmit={handleSaveSource}>
      <h3>{editingId ? t("settings.sources.editFormTitle") : t("settings.sources.addFormTitle")}</h3>

      <div class="field-row">
        <label>
          <span>{t("settings.sources.nameLabel")}</span>
          <input type="text" bind:value={formName} placeholder="Prometheus LAN" required />
        </label>
        <label>
          <span>{t("settings.sources.urlLabel")}</span>
          <input
            type="url"
            bind:value={formUrl}
            placeholder="http://192.168.50.10:9090"
            required
          />
        </label>
      </div>

      <div class="field-row">
        <label>
          <span>{t("settings.sources.authLabel")}</span>
          <select bind:value={formAuthType}>
            <option value="none">{t("settings.sources.authNone")}</option>
            <option value="bearer">{t("settings.sources.authBearer")}</option>
            <option value="basic">{t("settings.sources.authBasic")}</option>
          </select>
        </label>

        {#if formAuthType === "basic"}
          <label>
            <span>{t("settings.sources.usernameLabel")}</span>
            <input type="text" bind:value={formUsername} autocomplete="off" required />
          </label>
        {/if}
      </div>

      {#if formAuthType !== "none"}
        <div class="field-row">
          <label class="full">
            <span>{formAuthType === "bearer" ? t("settings.sources.authBearer") : t("settings.sources.passwordLabel")}</span>
            <input
              type="password"
              bind:value={formSecret}
              placeholder={canKeepStoredSecret
                ? t("settings.sources.secretKeepPlaceholder")
                : formHasSecret
                  ? t("settings.sources.secretChangedPlaceholder")
                  : t("settings.sources.secretEnterPlaceholder")}
              autocomplete="new-password"
            />
          </label>
        </div>
        {#if canKeepStoredSecret}
          <label class="checkbox-inline">
            <input type="checkbox" bind:checked={formClearSecret} />
            <span>{t("settings.sources.clearSecret")}</span>
          </label>
        {/if}
      {/if}

      <div class="form-actions">
        <button type="button" class="btn-secondary" onclick={handleTest} disabled={testing}>
          {testing ? t("settings.sources.testing") : t("settings.sources.testAndDiscover")}
        </button>
        <button type="submit" class="btn-primary" disabled={savingSource}>
          {savingSource ? t("common.saving") : t("settings.sources.saveSource")}
        </button>
      </div>

      {#if sourceError}
        <p class="banner banner-error" role="alert">{sourceError}</p>
      {/if}

      {#if testResult}
        {#if testResult.ok}
          <p class="banner banner-ok">
            {tn("settings.sources.connectedNodes", testResult.nodes.length, { latency: testResult.latencyMs })}
          </p>
        {:else}
          <p class="banner banner-error" role="alert">
            {t("settings.sources.testFailed", { error: testResult.error ? errorText(testResult.error) : t("settings.sources.unreachableFallback") })}
          </p>
        {/if}
      {/if}

      {#if formNodes.length > 0}
        <div class="nodes-editor">
          <span class="sub-title">{t("settings.sources.nodesTitle")}</span>
          {#each formNodes as node, idx (node.instance)}
            <div class="node-edit-row">
              <label class="checkbox-inline">
                <input
                  type="checkbox"
                  checked={!node.hidden}
                  onchange={(e) => {
                    formNodes[idx].hidden = !(e.currentTarget as HTMLInputElement).checked;
                  }}
                />
                <code>{node.instance}</code>
              </label>
              <input
                type="text"
                placeholder={t("settings.sources.aliasPlaceholder")}
                value={node.alias ?? ""}
                oninput={(e) => {
                  const val = (e.currentTarget as HTMLInputElement).value;
                  formNodes[idx].alias = val || null;
                }}
              />
              <label
                class="checkbox-inline hide-network-toggle"
                title={t("settings.sources.hideNetworkTitle")}
              >
                <input
                  type="checkbox"
                  checked={Boolean(node.hideNetwork)}
                  onchange={(e) => {
                    formNodes[idx].hideNetwork = (e.currentTarget as HTMLInputElement).checked;
                  }}
                />
                <span>{t("settings.sources.hideNetwork")}</span>
              </label>
            </div>
          {/each}
        </div>
      {/if}
    </form>
  </div>
  <form class="section-block" onsubmit={handleSaveMonitoring}>
    <div class="section-head"><h2>{t("settings.monitoring.collectTitle")}</h2></div>
    <div class="field-row">
      <label>
        <span>{t("settings.general.refreshInterval")}</span>
        <input type="number" min="5" max="300" bind:value={refreshSec} />
      </label>
      <label>
        <span>{t("settings.general.defaultRange")}</span>
        <select bind:value={defaultRange}>
          <option value="15m">{t("settings.general.range15m")}</option>
          <option value="1h">{t("settings.general.range1h")}</option>
          <option value="6h">{t("settings.general.range6h")}</option>
        </select>
      </label>
    </div>

    <span class="sub-title">{t("settings.monitoring.thresholdsTitle")}</span>
    <div class="thresholds-grid">
      <label>
        <span>{t("settings.general.cpuWarn")}</span>
        <input type="number" min="1" max="99" bind:value={cpuWarn} />
      </label>
      <label>
        <span>{t("settings.general.cpuCrit")}</span>
        <input type="number" min="1" max="100" bind:value={cpuCrit} />
      </label>
      <label>
        <span>{t("settings.general.ramWarn")}</span>
        <input type="number" min="1" max="99" bind:value={memWarn} />
      </label>
      <label>
        <span>{t("settings.general.ramCrit")}</span>
        <input type="number" min="1" max="100" bind:value={memCrit} />
      </label>
      <label>
        <span>{t("settings.general.diskWarn")}</span>
        <input type="number" min="1" max="99" bind:value={diskWarn} />
      </label>
      <label>
        <span>{t("settings.general.diskCrit")}</span>
        <input type="number" min="1" max="100" bind:value={diskCrit} />
      </label>
    </div>
    <p class="hint">{t("settings.monitoring.thresholdsHint")}</p>

    <div class="form-actions">
      <button type="submit" class="btn-primary" disabled={savingMonitoring}>
        {savingMonitoring ? t("common.applying") : t("common.apply")}
      </button>
    </div>
    {#if monitoringNotice}
      <p class="banner banner-ok">{monitoringNotice}</p>
    {/if}
  </form>

  <div class="section-block">
    <div class="section-head">
      <h2>{t("settings.widget.title")}</h2>
      <span class={config.widget.enabled ? "badge badge-ok" : "badge"}>
        {config.widget.enabled ? t("settings.widget.active") : t("settings.widget.disabled")}
      </span>
    </div>

    <label class="checkbox-inline">
      <input
        type="checkbox"
        checked={config.widget.enabled}
        onchange={(e) =>
          updateWidget({ enabled: (e.currentTarget as HTMLInputElement).checked })}
      />
      <span>{t("settings.widget.enable")}</span>
    </label>

    <fieldset class="widget-options" disabled={!config.widget.enabled}>
    <div class="widget-mode-group">
      <span class="sub-title">{t("settings.widget.displayTitle")}</span>
      <div class="segmented" role="group" aria-label={t("settings.widget.modeAria")}>
        <button
          type="button"
          class:active={config.widget.mode === "light"}
          aria-pressed={config.widget.mode === "light"}
          onclick={() => updateWidget({ mode: "light" as WidgetMode })}
        >
          {t("settings.widget.modeLight")}
        </button>
        <button
          type="button"
          class:active={config.widget.mode === "metrics"}
          aria-pressed={config.widget.mode === "metrics"}
          onclick={() => updateWidget({ mode: "metrics" as WidgetMode })}
        >
          {t("settings.widget.modeMetrics")}
        </button>
      </div>
    </div>

    {#if config.widget.mode === "metrics"}
      <div class="widget-checks-row">
        <span class="sub-title">{t("settings.widget.metricsTitle")}</span>
        <div class="checkbox-row">
          <label class="checkbox-inline">
            <input
              type="checkbox"
              checked={config.widget.showCpu}
              onchange={(e) =>
                updateWidget({ showCpu: (e.currentTarget as HTMLInputElement).checked })}
            />
            <span>CPU</span>
          </label>
          <label class="checkbox-inline">
            <input
              type="checkbox"
              checked={config.widget.showMemory}
              onchange={(e) =>
                updateWidget({ showMemory: (e.currentTarget as HTMLInputElement).checked })}
            />
            <span>RAM</span>
          </label>
          <label class="checkbox-inline">
            <input
              type="checkbox"
              checked={config.widget.showDisk}
              onchange={(e) =>
                updateWidget({ showDisk: (e.currentTarget as HTMLInputElement).checked })}
            />
            <span>{t("settings.widget.disk")}</span>
          </label>
        </div>
      </div>
    {/if}

    <div class="checkbox-row">
      <label class="checkbox-inline">
        <input
          type="checkbox"
          checked={config.widget.alwaysOnTop}
          onchange={(e) =>
            updateWidget({ alwaysOnTop: (e.currentTarget as HTMLInputElement).checked })}
        />
        <span>{t("settings.widget.alwaysOnTop")}</span>
      </label>
      <label class="checkbox-inline">
        <input
          type="checkbox"
          checked={config.widget.locked}
          onchange={(e) =>
            updateWidget({ locked: (e.currentTarget as HTMLInputElement).checked })}
        />
        <span>{t("settings.widget.lockPosition")}</span>
      </label>
    </div>

    <div class="form-actions">
      <button type="button" class="btn-secondary" onclick={handleResetWidgetPosition}>
        {t("settings.widget.resetPosition")}
      </button>
    </div>
    </fieldset>

    {#if widgetNotice}
      <p class="banner banner-ok">{widgetNotice}</p>
    {/if}
  </div>

  <div class="section-block">
    <div class="section-head"><h2>{t("settings.monitoring.nodesTitle")}</h2></div>
    <p class="hint">{t("settings.monitoring.nodesHint")}</p>
    {#if selectableWidgetNodes.length === 0}
      <p class="hint">{t("settings.widget.noServers")}</p>
    {:else}
      <table class="nodes-table">
        <thead>
          <tr>
            <th scope="col">{t("settings.monitoring.nodeColumn")}</th>
            <th scope="col">{t("settings.monitoring.sshColumn")}</th>
            <th scope="col">{t("settings.monitoring.widgetColumn")}</th>
            <th scope="col">{t("settings.monitoring.alertsColumn")}</th>
          </tr>
        </thead>
        <tbody>
          {#each selectableWidgetNodes as node (node.key)}
            {@const linked = serverForNode(config.sshServers, node)}
            <tr>
              <th scope="row">
                <span class="node-name">{node.label}</span>
                <small class="sub-meta">{node.instance}{#if multipleSources} · {node.sourceName}{/if}</small>
              </th>
              <td>{#if linked}{linked.label}{:else}<span class="sub-meta">{t("settings.monitoring.noSshServer")}</span>{/if}</td>
              <td>
                <input
                  type="checkbox"
                  aria-label={t("settings.monitoring.widgetAria", { name: node.label })}
                  checked={isWidgetNodeChecked(node.key)}
                  onchange={(e) => toggleWidgetNode(node.key, (e.currentTarget as HTMLInputElement).checked)}
                />
              </td>
              <td>
                <input
                  type="checkbox"
                  aria-label={t("settings.monitoring.alertsAria", { name: node.label })}
                  checked={nodeAlertsOn(config, node.sourceId, node.instance)}
                  onchange={(e) => setNodeAlerts(node.sourceId, node.instance, (e.currentTarget as HTMLInputElement).checked)}
                />
              </td>
            </tr>
          {/each}
        </tbody>
      </table>
    {/if}
    {#if nodesNotice}
      <p class="banner banner-error" role="alert">{nodesNotice}</p>
    {/if}
  </div>
  {:else if category === "terminal"}
  <TerminalSettings />

  <div class="section-block">
    <div class="section-head"><h2>{t("settings.general.transfersTitle")}</h2></div>
    <label class="inline-field">
      <span>{t("settings.general.simultaneousTransfers")}</span>
      <select value={config.transferConcurrency} onchange={(e) => setConcurrency(Number(e.currentTarget.value))}>
        {#each Array.from({ length: MAX_TRANSFER_CONCURRENCY }, (_, i) => i + 1) as n (n)}
          <option value={n}>{n}</option>
        {/each}
      </select>
    </label>
    <p class="hint">{t("settings.general.transfersHint")}</p>
    {#if transferNotice}
      <p class="banner banner-error" role="alert">{transferNotice}</p>
    {/if}
  </div>
  {:else}
  <div class="section-block">
    <div class="section-head">
      <h2>{t("settings.general.title")}</h2>
    </div>

    <div class="field-row">
      <label class="full">
        <span>{t("language.label")}</span>
        <select value={config.language} onchange={handleLanguageChange}>
          <option value="system">{t("language.system")}</option>
          <!-- Each language keeps its own name, whatever the interface language. -->
          <option value="fr" lang="fr">Français</option>
          <option value="en" lang="en">English</option>
          <option value="es" lang="es">Español</option>
          <option value="de" lang="de">Deutsch</option>
          <option value="pt-BR" lang="pt-BR">Português (Brasil)</option>
          <option value="it" lang="it">Italiano</option>
          <option value="nl" lang="nl">Nederlands</option>
        </select>
        <small class="hint">{t("language.hint")}</small>
      </label>
    </div>

    <label class="checkbox-inline">
      <input type="checkbox" checked={autostart} onchange={handleToggleAutostart} />
      <span>{t("settings.general.autostart")}</span>
    </label>

    <UpdateCheckSettings />

    {#if generalNotice}
      <p class="banner banner-error" role="alert">{generalNotice}</p>
    {/if}
  </div>

  <AppearanceSettings />

  <div class="section-block">
    <div class="section-head"><h2>{t("settings.security.title")}</h2></div>
    <AppLockSettings />
  <form class="security-form" onsubmit={handleSaveSecurity}>
    <div class="docker-root-setting">
      <label class="checkbox-inline">
        <input
          type="checkbox"
          checked={dockerAllowRoot}
          onchange={(e) => {
            dockerAllowRoot = (e.currentTarget as HTMLInputElement).checked;
            dockerAllowRootTouched = true;
          }}
        />
        <span>{t("settings.general.dockerAllowRoot")}</span>
      </label>
      <p class="hint">{t("settings.general.dockerAllowRootHint")}</p>
    </div>

    <div class="docker-root-setting">
      <label class="checkbox-inline">
        <input
          type="checkbox"
          checked={multiExecAllowRoot}
          onchange={(e) => {
            multiExecAllowRoot = (e.currentTarget as HTMLInputElement).checked;
            multiExecAllowRootTouched = true;
          }}
        />
        <span>{t("settings.general.multiExecAllowRoot")}</span>
      </label>
      <p class="hint">{t("settings.general.multiExecAllowRootHint")}</p>
    </div>

    <div class="form-actions">
      <button type="submit" class="btn-primary" disabled={savingSecurity}>
        {savingSecurity ? t("common.applying") : t("common.apply")}
      </button>
    </div>
    {#if securityNotice}
      <p class="banner banner-ok">{securityNotice}</p>
    {/if}
  </form>
  </div>

  <SettingsImportExport {onConfigSaved} />
  {/if}
  </div>
</section>

<style>
  /* Les blocs d'une catégorie sont empilés ici, pas dans .settings-view : sans gap ils se touchent. */
  .category-body {
    display: flex;
    flex-direction: column;
    gap: var(--space-3);
  }
  .category-tabs {
    display: flex;
    gap: 2px;
    overflow-x: auto;
    border-bottom: 1px solid var(--border);
    margin-bottom: 16px;
  }
  .category-tabs button {
    border: 0;
    border-bottom: 2px solid transparent;
    background: transparent;
    color: var(--muted);
    padding: 8px 12px;
    font: inherit;
    white-space: nowrap;
    cursor: pointer;
  }
  .category-tabs button:hover {
    color: var(--text);
  }
  .category-tabs button.active {
    color: var(--accent);
    border-bottom-color: var(--accent);
  }
  .node-edit-row {
    grid-template-columns: minmax(0, 1fr) minmax(0, 1fr) auto;
  }
  .hide-network-toggle {
    white-space: nowrap;
  }
  .widget-options {
    border: 0;
    margin: 0;
    padding: 0;
    display: flex;
    flex-direction: column;
    gap: 12px;
  }
  .widget-options:disabled {
    opacity: 0.5;
  }
  .security-form {
    display: grid;
    gap: 12px;
  }
  .nodes-table {
    width: 100%;
    border-collapse: collapse;
    font-size: var(--font-size-sm);
  }
  .nodes-table th,
  .nodes-table td {
    padding: 6px 8px;
    border-bottom: 1px solid var(--border);
    text-align: left;
    vertical-align: middle;
  }
  .nodes-table thead th {
    color: var(--muted);
    font-weight: 600;
  }
  .nodes-table th[scope="row"] {
    font-weight: 500;
  }
  .nodes-table th[scope="row"] .sub-meta {
    display: block;
  }
  .nodes-table td:nth-child(n + 3),
  .nodes-table thead th:nth-child(n + 3) {
    text-align: center;
    width: 5.5rem;
  }
  .server-row {
    display: flex;
    align-items: center;
    gap: 10px;
    min-width: 0;
  }
  .server-icon {
    width: 32px;
    height: 32px;
    flex-shrink: 0;
    display: inline-flex;
    align-items: center;
    justify-content: center;
    border-radius: 8px;
    background: var(--surface-alt);
    font-weight: 600;
  }
  .inline-field {
    display: flex;
    align-items: center;
    gap: 12px;
  }
  .docker-root-setting {
    display: flex;
    flex-direction: column;
    gap: 4px;
    margin-top: 8px;
  }
  .docker-root-setting .hint {
    margin: 0;
  }
</style>
