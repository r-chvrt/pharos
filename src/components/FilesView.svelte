<script lang="ts">
  import { notify } from "../lib/toasts";
  import { errorText } from "../lib/errors";
  import { onDestroy, onMount, tick } from "svelte";
  import { formatBytes } from "../lib/format";
  import { t } from "../lib/locale";
  import Icon from "./Icon.svelte";
  import {
    formatJsonPreview,
    formatNumberedLines,
    isJsonPath,
    isTooLargeForPreview,
    MAX_PREVIEW_BYTES,
    searchPreviewLines,
  } from "../lib/sftp-preview";
  import {
    breadcrumb,
    busyPaths,
    canDownload,
    canOpen,
    downloadLabel,
    filesApi,
    formatDate,
    isFinished,
    isPreviewablePath,
    onSftpDragDrop,
    progressPercent,
    pruneStarted,
    reduceDownloads,
    sortEntries,
    toFsError,
    typeLetter,
    type DownloadEvent,
    type FsErrorView,
    type Listing,
    type RemoteEntry,
    type SftpRoot,
    type SortKey,
    type TextPreview,
  } from "../lib/files";

  interface Props {
    sessionId: number | null;
    active: boolean;
    /** `allowWrites` is on for this server. */
    canUpload?: boolean;
  }

  let { sessionId, active, canUpload = false }: Props = $props();
  let picking = $state(false);
  let dragOver = $state(false);
  // eslint-disable-next-line svelte/prefer-svelte-reactivity -- bookkeeping, never rendered
  const seenUploads = new Set<number>();

  let roots = $state<SftpRoot[]>([]);
  let root = $state<SftpRoot | null>(null);
  let listing = $state<Listing | null>(null);
  let loading = $state(false);
  let error = $state<FsErrorView | null>(null);
  let sortKey = $state<SortKey>("name");
  let ascending = $state(true);
  let downloads = $state<Record<number, DownloadEvent>>({});
  // Remote path of each download started from this view, and those whose dialog is open.
  let started = $state<Record<number, string>>({});
  let pending = $state<string[]>([]);
  let loadedFor: number | null = null;
  let listingSeq = 0;
  let requestedPath: string | null = null;
  let unlisten: (() => void) | null = null;

  let previewEntry = $state<RemoteEntry | null>(null);
  let preview = $state<TextPreview | null>(null);
  let previewError = $state<FsErrorView | null>(null);
  let previewLoading = $state(false);
  let previewQuery = $state("");
  let prettyJson = $state(true);
  let previewTrigger: HTMLButtonElement | null = null;
  let previewPanel = $state<HTMLElement | null>(null);
  // Ignore a late answer when another file was opened in the meantime.
  let previewSeq = 0;

  const entries = $derived(listing ? sortEntries(listing.entries, sortKey, ascending) : []);
  const crumbs = $derived(root && listing ? breadcrumb(root, listing.path) : []);
  const busy = $derived(busyPaths(pending, started, downloads));
  const myDownloads = $derived(Object.values(downloads).filter((d) => d.sessionId === sessionId).reverse());
  const previewIsJson = $derived(previewEntry ? isJsonPath(previewEntry.path) : false);
  const formattedJson = $derived(
    preview && previewIsJson ? formatJsonPreview(preview.text, preview.truncated) : null,
  );
  const displayedPreviewSource = $derived(
    preview ? (prettyJson && formattedJson?.valid ? formattedJson.formatted : preview.text) : "",
  );
  const previewSearch = $derived(
    preview ? searchPreviewLines(displayedPreviewSource, previewQuery) : { lines: [], totalLines: 0, matchedLines: 0 },
  );
  const formattedPreviewText = $derived(formatNumberedLines(previewSearch.lines));
  const previewSize = $derived(preview?.size ?? previewEntry?.size ?? null);

  let unlistenDrop: (() => void) | null = null;

  onMount(async () => {
    unlisten = await filesApi
      .onDownload((event) => {
        downloads = reduceDownloads(downloads, event);
        started = pruneStarted(started, downloads);
        // Show newly sent files once each upload ends.
        if (event.direction === "up" && event.state === "done" && event.sessionId === sessionId) {
          if (!seenUploads.has(event.downloadId) && listing) {
            seenUploads.add(event.downloadId);
            // An upload refresh must not supersede navigation to another folder.
            if (!loading || requestedPath === listing.path) void open(listing.path);
          }
        }
      })
      .catch(() => null);

    unlistenDrop = await onSftpDragDrop((event) => {
        if (!active || !canUpload || sessionId === null || !listing) {
          dragOver = false;
          return;
        }
        if (event.kind === "over") {
          dragOver = true;
        } else if (event.kind === "leave") {
          dragOver = false;
        } else if (event.kind === "drop") {
          dragOver = false;
          if (event.token) void dropFiles(event.token);
        }
      })
      .catch(() => null);
  });
  onDestroy(() => {
    listingSeq += 1;
    unlisten?.();
    unlistenDrop?.();
  });

  // Load roots the first time the tab is shown for a connected session.
  $effect(() => {
    if (sessionId === loadedFor) return;
    listingSeq += 1;
    loadedFor = null;
    requestedPath = null;
    roots = [];
    root = null;
    listing = null;
    loading = false;
    error = null;
    started = {};
    pending = [];
    closePreview();
    if (active && sessionId !== null) {
      loadedFor = sessionId;
      void loadRoots(sessionId);
    }
  });

  async function loadRoots(id: number) {
    const seq = ++listingSeq;
    loading = true;
    error = null;
    try {
      const next = await filesApi.roots(id);
      if (seq !== listingSeq || id !== sessionId) return;
      roots = next;
      root = roots[0] ?? null;
      if (root) void open(root.path);
    } catch (err) {
      if (seq === listingSeq && id === sessionId) error = toFsError(err);
    } finally {
      if (seq === listingSeq && id === sessionId) loading = false;
    }
  }

  async function open(path: string) {
    const id = sessionId;
    if (id === null) return;
    const seq = ++listingSeq;
    requestedPath = path;
    if (previewEntry && listing && path !== listing.path) closePreview();
    loading = true;
    error = null;
    try {
      const next = await filesApi.list(id, path);
      if (seq !== listingSeq || id !== sessionId) return;
      listing = next;
      root = roots.find((r) => r.path === next.root) ?? root;
    } catch (err) {
      if (seq === listingSeq && id === sessionId) error = toFsError(err);
    } finally {
      if (seq === listingSeq && id === sessionId) loading = false;
    }
  }

  function selectRoot(path: string) {
    root = roots.find((r) => r.path === path) ?? null;
    if (root) void open(root.path);
  }

  function canPreview(entry: RemoteEntry): boolean {
    return canDownload(entry) && isPreviewablePath(entry.path);
  }

  function previewErrorMessage(err: FsErrorView): string {
    if (err.code === "not_text") {
      return t("files.notTextError");
    }
    if (err.code === "preview_too_large") {
      return t("files.previewTooLarge", {
        size: err.detail ?? t("files.unknownSize"),
        limit: formatBytes(MAX_PREVIEW_BYTES),
      });
    }
    return errorText(err);
  }

  async function openPreview(entry: RemoteEntry, trigger: HTMLButtonElement) {
    if (sessionId === null) return;
    previewTrigger = trigger;
    const seq = ++previewSeq;
    previewEntry = entry;
    preview = null;
    previewError = null;
    previewQuery = "";
    prettyJson = true;
    if (isTooLargeForPreview(entry)) {
      previewLoading = false;
      previewError = { code: "preview_too_large", detail: formatBytes(entry.size) };
      await tick();
      previewPanel?.focus();
      return;
    }
    previewLoading = true;
    await tick();
    previewPanel?.focus();
    try {
      const next = await filesApi.readText(sessionId, entry.path);
      if (seq !== previewSeq) return;
      preview = next;
    } catch (err) {
      if (seq !== previewSeq) return;
      previewError = toFsError(err);
    } finally {
      if (seq === previewSeq) previewLoading = false;
    }
  }

  async function dismissPreview() {
    closePreview();
    await tick();
    previewTrigger?.focus();
    previewTrigger = null;
  }

  function closePreview() {
    previewSeq += 1;
    previewEntry = null;
    preview = null;
    previewError = null;
    previewQuery = "";
    previewLoading = false;
  }

  function onPreviewKey(event: KeyboardEvent) {
    if (event.key === "Escape" && previewEntry) {
      event.preventDefault();
      void dismissPreview();
    }
  }

  async function copyPreview() {
    if (!preview) return;
    try {
      await navigator.clipboard.writeText(displayedPreviewSource);
      notify("success", t("common.copied"));
    } catch {
      notify("error", t("common.copyFailed"));
    }
  }

  function sortBy(key: SortKey) {
    if (sortKey === key) ascending = !ascending;
    else {
      sortKey = key;
      ascending = true;
    }
  }

  async function download(entry: RemoteEntry) {
    if (sessionId === null || busy.has(entry.path)) return;
    error = null;
    pending = [...pending, entry.path];
    try {
      const id = await filesApi.download(sessionId, entry.path);
      if (id !== null) started = pruneStarted({ ...started, [id]: entry.path }, downloads);
    } catch (err) {
      error = toFsError(err);
    } finally {
      pending = pending.filter((p) => p !== entry.path);
    }
  }

  async function sendFiles() {
    if (sessionId === null || !listing || picking) return;
    error = null;
    picking = true;
    try {
      await filesApi.upload(sessionId, listing.path);
    } catch (err) {
      error = toFsError(err);
    } finally {
      picking = false;
    }
  }

  async function dropFiles(dropToken: string) {
    if (sessionId === null || !listing || !canUpload || picking) return;
    error = null;
    picking = true;
    try {
      await filesApi.upload(sessionId, listing.path, dropToken);
    } catch (err) {
      error = toFsError(err);
    } finally {
      picking = false;
    }
  }

  function sortMark(key: SortKey): string {
    return sortKey === key ? (ascending ? " ▲" : " ▼") : "";
  }
</script>

<section class="files-pane" class:hidden={!active} class:drag-over={dragOver && canUpload} aria-label={t("files.paneAria")}>
  {#if sessionId === null}
    <div class="files-empty">
      <p>{t("files.connectHint")}</p>
    </div>
  {:else}
    <div class="files-toolbar">
      <div class="file-access-controls">
        {#if canUpload}
          <span class="ro-badge writable" title={t("files.uploadAllowedTitle")}>
            {t("files.uploadAllowed")}
          </span>
        {:else}
          <span class="ro-badge" title={t("files.readOnlyTitle")}>{t("common.readOnly")}</span>
        {/if}
        {#if roots.length > 1}
          <label class="root-select">
            {t("files.rootLabel")}
            <select value={root?.path ?? ""} onchange={(e) => selectRoot(e.currentTarget.value)}>
              {#each roots as r (r.path)}
                <option value={r.path}>{r.path}</option>
              {/each}
            </select>
          </label>
        {/if}
      </div>
      <nav class="crumbs" aria-label={t("files.breadcrumbAria")}>
        {#each crumbs as crumb, i (crumb.path)}
          {#if i > 0}<span class="sep">/</span>{/if}
          <button type="button" class="btn-ghost" onclick={() => open(crumb.path)}>{crumb.label}</button>
        {/each}
      </nav>
      <span class="spacer"></span>
      {#if canUpload}
        <button type="button" class="btn-primary" disabled={!listing || picking} onclick={sendFiles}>
          {t("files.uploadButton")}
        </button>
      {/if}
      <button type="button" class="btn-secondary" disabled={loading} onclick={() => { if (listing) void open(listing.path); else if (sessionId !== null) void loadRoots(sessionId); }}>
        {loading ? "…" : t("common.refresh")}
      </button>
    </div>

    {#if dragOver && canUpload && listing}
      <p class="drop-banner" role="status">{t("files.dropBanner", { dir: listing.path })}</p>
    {/if}
    {#if error}
      <p class="files-error" role="alert">{errorText(error)}</p>
    {/if}
    {#if listing?.truncated}
      <p class="files-truncated" role="status">
        {t("files.truncatedDir", { shown: listing.entries.length, total: listing.total })}
      </p>
    {/if}

    <div class="files-body" aria-busy={loading}>
    {#if !listing}
      {#if loading || !error}
        <p class="files-empty" role="status">{loading ? t("common.loading") : t("files.noRoots")}</p>
      {/if}
    {:else}
    <div class="files-table-wrap">
      <table class="files-table">
        <thead>
          <tr>
            <th><button type="button" onclick={() => sortBy("name")}>{t("files.colName")}{sortMark("name")}</button></th>
            <th class="num"><button type="button" onclick={() => sortBy("size")}>{t("files.colSize")}{sortMark("size")}</button></th>
            <th><button type="button" onclick={() => sortBy("modified")}>{t("files.colModified")}{sortMark("modified")}</button></th>
            <th>{t("files.colPermissions")}</th>
            <th><span class="visually-hidden">{t("files.colActions")}</span></th>
          </tr>
        </thead>
        <tbody>
          {#each entries as entry (entry.path)}
            <tr>
              <td class="name">
                {#if canOpen(entry)}
                  <button type="button" class="link entry-label" onclick={() => open(entry.path)}><span class="entry-icon folder"><Icon name="folder" size={14} /></span>{entry.name}</button>
                {:else if canPreview(entry)}
                  <button
                    type="button"
                    class="link entry-label"
                    title={t("files.previewTitle", { name: entry.name })}
                    onclick={(event) => openPreview(entry, event.currentTarget)}
                  >
                    <span class="entry-icon"><Icon name="file" size={14} /></span>{entry.name}
                  </button>
                {:else}
                  <span class="entry-label"><span class="entry-icon" class:folder={entry.kind === "dir"}><Icon name={entry.kind === "dir" ? "folder" : entry.kind === "symlink" ? "link" : "file"} size={14} /></span>{entry.name}</span>
                {/if}
                {#if entry.kind === "symlink"}
                  <span class="link-target" class:outside={entry.linkAllowed === false}>
                    → {entry.linkTarget ?? t("files.missingLinkTarget")}{entry.linkAllowed === false ? t("files.outsideRoot") : ""}
                  </span>
                {/if}
              </td>
              <td class="num">{entry.kind === "file" ? formatBytes(entry.size) : ""}</td>
              <td>{formatDate(entry.modified)}</td>
              <td class="mono">{typeLetter(entry)}{entry.permissions ?? "?????????"}</td>
              <td>
                {#if canDownload(entry)}
                  <button
                    type="button"
                    class="btn-ghost"
                    disabled={busy.has(entry.path)}
                    title={busy.has(entry.path) ? t("files.downloadingTitle") : undefined}
                    onclick={() => download(entry)}
                  >
                    {busy.has(entry.path) ? t("files.inProgress") : t("files.download")}
                  </button>
                {/if}
              </td>
            </tr>
          {:else}
            {#if listing && !loading}
              <tr><td colspan="5" class="muted">{t("files.emptyDir")}</td></tr>
            {/if}
          {/each}
        </tbody>
      </table>
    </div>
    {/if}

    {#if previewEntry}
      <!-- Escape closes the preview only when focus is inside it (not from the terminal). -->
      <!-- svelte-ignore a11y_no_noninteractive_element_interactions -->
      <aside
        class="preview-panel"
        aria-label={t("files.previewAria", { name: previewEntry.name })}
        tabindex="-1"
        bind:this={previewPanel}
        onkeydown={onPreviewKey}
      >
        <header class="preview-head">
          <div class="preview-title">
            <h3>{previewEntry.name}</h3>
            <span class="preview-meta">
              {previewSize === null ? t("files.unknownSize") : formatBytes(previewSize)}
              {#if preview?.truncated}{t("files.truncatedShort")}{/if}
            </span>
          </div>
          <button
            type="button"
            class="btn-ghost preview-close"
            aria-label={t("files.closePreviewAria")}
            title={t("files.closePreviewTitle")}
            onclick={dismissPreview}
          >
            <Icon name="close" size={14} />
          </button>
        </header>

        <div class="preview-tools">
          <input
            type="search"
            placeholder={t("files.searchPlaceholder")}
            aria-label={t("files.searchAria")}
            bind:value={previewQuery}
          />
          {#if formattedJson?.valid}
            <button
              type="button"
              class="btn-ghost"
              aria-pressed={prettyJson}
              onclick={() => (prettyJson = !prettyJson)}
            >
              {prettyJson ? t("files.jsonRaw") : t("files.jsonPretty")}
            </button>
          {/if}
          <button type="button" class="btn-secondary" disabled={!preview} onclick={copyPreview}>{t("common.copy")}</button>
          {#if preview && previewQuery.trim()}
            <span class="preview-meta" role="status">
              {t("files.searchMatches", { matched: previewSearch.matchedLines, total: previewSearch.totalLines })}
            </span>
          {/if}
        </div>

        {#if preview?.truncated}
          <p class="preview-truncated" role="status">{t("files.previewTruncated")}</p>
        {/if}

        {#if previewLoading}
          <p class="preview-state">{t("common.loading")}</p>
        {:else if previewError}
          <p class="files-error" role="alert">{previewErrorMessage(previewError)}</p>
        {:else if preview}
          {#if previewSearch.lines.length === 0 && previewQuery.trim()}
            <p class="preview-state">{t("files.noMatchingLine")}</p>
          {:else}
            <pre class="preview-lines" role="region" aria-label={previewEntry.name}>{formattedPreviewText}</pre>
          {/if}
        {/if}
      </aside>
    {/if}
    </div>

    {#if myDownloads.length > 0}
      <ul class="downloads" aria-label={t("files.transfersAria")}>
        {#each myDownloads as d (d.downloadId)}
          <li class={`dl dl-${d.state}`}>
            <span class="dl-name"><Icon name={d.direction === "up" ? "arrow-up" : "arrow-down"} size={13} /><span class="visually-hidden">{d.direction === "up" ? t("files.uploadDirection") : t("files.downloadDirection")}</span> {d.name}</span>
            {#if d.state === "running"}
              <progress max="100" value={progressPercent(d) ?? undefined}></progress>
            {/if}
            <span class="dl-label">{downloadLabel(d)}</span>
            {#if !isFinished(d)}
              <button type="button" class="btn-ghost danger" onclick={() => filesApi.cancel(d.downloadId)}>{t("common.cancel")}</button>
            {/if}
          </li>
        {/each}
      </ul>
    {/if}
  {/if}
</section>

<style>
  .files-pane {
    container: files / inline-size;
    display: flex;
    flex-direction: column;
    flex: 1;
    min-height: 0;
  }
  .files-pane.hidden {
    display: none;
  }
  .files-toolbar {
    display: flex;
    align-items: center;
    gap: 8px;
    padding: 8px var(--space-4);
    border-bottom: 1px solid var(--border);
    background: var(--surface);
    flex-wrap: wrap;
  }
  .ro-badge {
    border: 1px solid color-mix(in srgb, var(--warn) 45%, transparent);
    background: color-mix(in srgb, var(--warn) 10%, transparent);
    color: var(--warn);
    border-radius: var(--radius-full);
    padding: 2px 9px;
    font-size: var(--font-size-xs);
    font-weight: 700;
    text-transform: uppercase;
  }
  .ro-badge.writable {
    border-color: color-mix(in srgb, var(--ok) 45%, transparent);
    background: color-mix(in srgb, var(--ok) 10%, transparent);
    color: var(--ok);
  }
  .file-access-controls {
    display: flex;
    flex: 0 0 auto;
    align-items: center;
    gap: 8px;
  }
  .root-select {
    display: flex;
    gap: 4px;
    align-items: center;
  }
  .crumbs {
    display: flex;
    align-items: center;
    flex-wrap: wrap;
  }
  .sep {
    color: var(--muted);
  }
  .spacer {
    flex: 1;
  }
  .files-error {
    margin: 0;
    padding: 8px 12px;
    color: var(--crit);
    border-bottom: 1px solid var(--border);
  }
  .files-truncated {
    margin: 0;
    padding: 6px 12px;
    color: var(--warn);
    border-bottom: 1px solid var(--border);
  }
  .files-body {
    display: flex;
    flex: 1;
    min-height: 0;
    min-width: 0;
    gap: 12px;
    padding: 12px 16px 16px;
  }
  .files-table-wrap {
    flex: 1;
    min-width: 0;
    min-height: 0;
    overflow: auto;
    border: 1px solid var(--border);
    border-radius: var(--radius-xl);
    box-shadow: var(--shadow-md);
    background: var(--surface);
  }
  .preview-panel {
    display: flex;
    flex-direction: column;
    flex: 0 0 auto;
    width: min(520px, 55%);
    min-height: 0;
    border: 1px solid var(--border);
    border-radius: var(--radius-xl);
    box-shadow: var(--shadow-md);
    background: var(--surface);
    overflow: hidden;
  }
  .preview-panel:focus {
    outline: 2px solid var(--focus);
    outline-offset: -2px;
  }
  .preview-head {
    display: flex;
    align-items: flex-start;
    justify-content: space-between;
    gap: 8px;
    padding: 10px 14px;
    border-bottom: 1px solid var(--border);
    background: var(--surface-alt);
  }
  .preview-title {
    min-width: 0;
  }
  .preview-title h3 {
    margin: 0;
    font-size: var(--font-size-lg);
    overflow-wrap: anywhere;
  }
  .preview-meta {
    color: var(--muted);
    font-size: var(--font-size-xs);
  }
  .preview-close {
    flex-shrink: 0;
    display: inline-flex;
    align-items: center;
    justify-content: center;
    padding: 5px;
    line-height: 1;
  }
  .preview-tools {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 8px;
    padding: 8px 12px;
    border-bottom: 1px solid var(--border);
  }
  .preview-tools input {
    flex: 1;
    min-width: 120px;
    font: inherit;
    padding: 4px 8px;
    border: 1px solid var(--border-strong);
    border-radius: var(--radius-md);
    background: var(--surface);
    color: var(--text);
  }
  .preview-truncated {
    margin: 0;
    padding: 6px 10px;
    color: var(--warn);
    border-bottom: 1px solid var(--border);
  }
  .preview-state {
    margin: 0;
    padding: 12px 14px;
    color: var(--muted);
  }
  @container files (max-width: 900px) {
    .preview-panel {
      width: min(420px, 65%);
    }
  }
  @container files (max-width: 640px) {
    .files-table-wrap:has(+ .preview-panel) { visibility: hidden; }
    .files-body {
      position: relative;
    }
    .preview-panel {
      position: absolute;
      inset: 12px 16px 16px;
      z-index: 5;
      width: auto;
    }
  }
  .files-table {
    width: 100%;
    border-collapse: collapse;
  }
  .files-table th,
  .files-table td {
    text-align: left;
    padding: 7px 12px;
    border-bottom: 1px solid var(--border);
    white-space: nowrap;
  }
  .files-table thead th {
    position: sticky;
    top: 0;
    background: var(--surface-alt);
    color: var(--muted);
    font-size: var(--font-size-sm);
    font-weight: 600;
  }
  .files-table tbody tr:last-child td {
    border-bottom: 0;
  }
  .files-table tbody tr:hover {
    background: var(--surface-hover);
  }
  .files-table th button {
    border: 0;
    background: none;
    color: inherit;
    font: inherit;
    font-weight: 600;
    cursor: pointer;
    padding: 0;
  }
  .files-table .num {
    text-align: right;
    font-variant-numeric: tabular-nums;
  }
  .entry-label {
    display: inline-flex;
    align-items: center;
    gap: 6px;
  }
  .entry-icon {
    display: inline-flex;
    align-items: center;
    color: var(--muted);
    flex-shrink: 0;
  }
  .entry-icon.folder {
    color: var(--accent);
  }
  .name {
    white-space: normal;
  }
  .link {
    border: 0;
    background: none;
    color: var(--accent);
    font: inherit;
    cursor: pointer;
    padding: 0;
  }
  .link-target {
    display: block;
    color: var(--muted);
    font-size: var(--font-size-sm);
    font-family: var(--font-mono);
  }
  .link-target.outside {
    color: var(--warn);
  }
  .mono {
    font-family: var(--font-mono);
  }
  .muted {
    color: var(--muted);
  }
  .files-empty {
    margin: auto;
    max-width: 420px;
    padding: 20px 24px;
    border: 1px dashed var(--border-strong);
    border-radius: var(--radius-xl);
    background: var(--surface);
    box-shadow: var(--shadow-sm);
    text-align: center;
    color: var(--muted);
  }
  .downloads {
    list-style: none;
    margin: 0;
    padding: 8px 16px;
    border-top: 1px solid var(--border);
    background: var(--surface);
    display: grid;
    gap: 6px;
    max-height: 140px;
    overflow: auto;
  }
  .dl {
    display: flex;
    align-items: center;
    gap: 8px;
  }
  .dl-name {
    display: inline-flex;
    align-items: center;
    gap: 5px;
    font-weight: 600;
  }
  .dl-error .dl-label {
    color: var(--crit);
  }
  .dl-done .dl-label {
    color: var(--ok);
  }
  .visually-hidden {
    position: absolute;
    width: 1px;
    height: 1px;
    overflow: hidden;
    clip: rect(0 0 0 0);
  }
  .files-pane.drag-over {
    outline: 2px dashed var(--accent);
    outline-offset: -4px;
  }
  .drop-banner {
    margin: 0;
    padding: 8px 12px;
    background: var(--surface-alt);
    border-bottom: 1px solid var(--accent);
    color: var(--text);
    font-size: var(--font-size-sm);
    font-weight: 600;
  }
  .preview-lines {
    flex: 1;
    min-height: 0;
    margin: 0;
    overflow: auto;
    padding: 10px 14px;
    background: var(--surface-alt);
    font-family: var(--font-mono);
    font-size: var(--font-size-sm);
    line-height: 1.45;
    white-space: pre-wrap;
    word-break: break-word;
  }
</style>
