import { expect, test } from "bun:test";
import { readFileSync } from "node:fs";
import { resolve } from "node:path";

function component(name: string) {
  return readFileSync(resolve(import.meta.dir, "../components", name + ".svelte"), "utf8");
}

const app = component("FullApp");

test("the title bar, drawer and lock screen share one height", () => {
  expect(app).toContain("--title-bar-height: 38px");
  for (const name of ["WindowTitleBar", "EventLogDrawer", "LockScreen"]) {
    expect(component(name)).toContain("var(--title-bar-height)");
  }
});

test("startup errors expose a retry independent of the settings tab", () => {
  expect(app.includes('onclick={loadConsole}')).toBe(true);
  expect(app.indexOf("onclick={loadConsole}")).toBeLessThan(app.indexOf("<ConsoleSidebar"));
  expect(app.match(/onConfigEvent\(/g)).toHaveLength(1);
});

test("the event log is closed while the console is locked", () => {
  expect(app.includes("open={showEventLog && !lock.locked}")).toBe(true);
});

test("a stale Docker request cannot publish its rows or logs", () => {
  const view = component("ServerDockerView");
  for (const id of ["listRequest", "logRequest"]) {
    expect(view.includes(`if (request !== ${id}) return;`)).toBe(true);
    expect(view.includes(`if (request === ${id})`)).toBe(true);
  }
  expect(view.includes("onDestroy(")).toBe(true);
});

test("the server tools stay in a horizontal tablist", () => {
  const toolbar = app.slice(app.indexOf('class="tool-tabs"'), app.indexOf('class="terminal-actions"'));
  expect(toolbar).toContain('role="tablist"');
  expect(toolbar).toContain('aria-orientation="horizontal"');
  expect(toolbar).toContain('toolTab("terminal"');
  expect(toolbar).toContain('toolTab("files"');
  expect(toolbar).toContain('toolTab("docker"');
  expect(app).toContain('role="tabpanel"');
  expect(app).not.toContain("tool-rail");
});

test("connections stay in the sidebar with Settings below Events", () => {
  const sidebar = component("ConsoleSidebar");
  const footer = sidebar.slice(sidebar.indexOf("<footer"), sidebar.indexOf("</footer>"));
  const servers = sidebar.slice(sidebar.indexOf('class="server-list"'), sidebar.indexOf("</ul>"));
  expect(servers.match(/data-server-open/g)).toHaveLength(1);
  expect(servers).toContain("onOpenServer(server)");
  expect(servers).toContain("onDisconnect(server.id)");
  expect(servers).toContain("onReconnect(server.id)");
  expect(servers).toContain("closeSession(server.id, event)");
  expect(app).not.toContain("<SessionTabs");
  expect(footer).toContain("onclick={onToggleEventLog}");
  expect(footer.indexOf("onclick={onOpenSettings}")).toBeGreaterThan(footer.indexOf("onclick={onToggleEventLog}"));
});

test("expanded connections put SSH settings after the server name and before session actions", () => {
  const sidebar = component("ConsoleSidebar");
  const row = sidebar.slice(sidebar.indexOf('class="server-open"'), sidebar.indexOf("</li>"));
  const header = row.slice(0, row.indexOf('class="server-actions"'));
  expect(header).toMatch(/<\/button>\s*\{#if !collapsed\}\s*<button[^]*?onEditServer\(server\)/);
  expect(header).toContain('title={t("full.sshSettingsTitle")}');
  expect(header).toContain('aria-label={t("full.sshSettingsAria"');
  expect(sidebar).toMatch(/\.server-name\s*\{[^}]*margin-inline-end: var\(--server-edit-size\)/);
  expect(sidebar).toMatch(/\.server-edit\s*\{[^}]*width: var\(--server-edit-size\)/);
  expect(row).toMatch(/\{#if open\}\s*<div class="server-actions">/);
  expect(sidebar).toMatch(/\.server-name\s*\{[^}]*overflow-wrap: anywhere/);
});

test("Events and Settings share the straight server marker when active", () => {
  const sidebar = component("ConsoleSidebar");
  const marker = sidebar.match(/li\[data-link\]::before,[^{]+\{[^}]+\}/)?.[0] ?? "";
  expect(marker).toContain('.settings-link[aria-expanded="true"]::before');
  expect(marker).toContain('.settings-link[aria-current="page"]::before');
  expect(marker).toMatch(/top: 8px;\s*bottom: 8px;\s*width: 3px;/);
  expect(marker).toContain("border-radius: var(--radius-full)");
  expect(sidebar).toMatch(/\.settings-link\[aria-expanded="true"\]::before\s*\{[^}]*background: var\(--accent\)/);
  expect(sidebar).not.toContain("box-shadow: inset 3px 0");
});

test("tools belong to each session and the event log reuses session navigation", () => {
  expect(app).toContain("views[activeServer.id]");
  expect(app).toContain("delete views[serverId]");
  expect(app.slice(app.indexOf("function openEventEntry"), app.indexOf("let closePrompt")).includes("openSession(server)")).toBe(true);
  expect(app.includes('{#if selectedTool === "terminal"}')).toBe(true);
});

test("clearing the event log and sending commands require a safe confirmation", () => {
  for (const name of ["EventLogDrawer", "MultiExecView"]) {
    const view = component(name);
    expect(view.includes("showModal()")).toBe(true);
    expect(view.includes("cancelButton?.focus()")).toBe(true);
  }
  expect(component("EventLogDrawer").includes("onclick={onClear}")).toBe(false);
});

test("discarding pending changes uses a shared dialog with Cancel focused", () => {
  expect(app.includes("discardDialog.showModal()")).toBe(true);
  expect(app.includes("stayButton.focus()")).toBe(true);
  const panel = component("SettingsPanel");
  expect(panel.includes("if (sourceDirty) confirmDiscard(action)")).toBe(true);
  expect(panel.includes("switchSource(startNewSource)")).toBe(true);
  expect(panel.includes("switchSource(() => startEditSource(src))")).toBe(true);
});

test("the toast countdown pauses during hover and focus, and only successes expire", () => {
  const stack = component("ToastStack");
  expect(stack).toContain('toast.kind === "success" ? expire(toast.id) : undefined');
  for (const event of ["pointerenter", "pointerleave", "focusin", "focusout"]) {
    expect(stack).toContain('addEventListener("' + event + '"');
  }
  expect(stack).toContain("remaining -=");
});

test("secondary settings collapse within the same container", () => {
  for (const name of ["SettingsImportExport", "TerminalSettings", "AppearanceSettings"]) {
    expect(component(name)).toContain("@container settings (max-width: 640px)");
  }
  expect(component("AppLockSettings")).toContain('class="form-actions"');
  const css = readFileSync(resolve(import.meta.dir, "../app.css"), "utf8");
  expect(css).toMatch(/@container settings [^{]+\{[^@]*?\.form-actions \{ flex-wrap: wrap/);
});

test("settings feedback and appearance controls are accessible", () => {
  for (const name of ["SettingsPanel", "AppLockSettings", "SettingsImportExport", "UpdateCheckSettings"]) {
    expect(component(name).includes("banner-")).toBe(false);
    expect(component(name).includes('notify("error"')).toBe(true);
  }
  expect(component("AppearanceSettings").match(/type="radio"/g)).toHaveLength(6);
  expect(component("SshServerForm").includes('aria-invalid')).toBe(true);
});

test("SFTP explains missing roots and returns keyboard focus after preview", () => {
  const view = component("FilesView");
  expect(view.includes('t("files.noRoots")')).toBe(true);
  expect(view.includes("previewTrigger?.focus()")).toBe(true);
  expect(view.includes(".preview-panel:focus")).toBe(true);
});

test("cached metrics and failed multi-log reads are labelled", () => {
  expect(component("ServerMetricsView").includes('"serverMetrics.lastAvailable"')).toBe(true);
  expect(component("MultiDockerLogsView").includes('"docker.multiLogsFailed"')).toBe(true);
  expect(component("MultiDockerLogsView").includes('"docker.noLog"')).toBe(true);
});

test("long commands and server headings can wrap inside the results", () => {
  const view = component("MultiExecResults");
  expect(view).toMatch(/\.results \{[^}]*overflow-wrap: anywhere/);
  expect(view).toMatch(/\.results-head \{[^}]*flex-wrap: wrap/);
  expect(view).toMatch(/summary \{[^}]*flex-wrap: wrap/);
});

test("narrow Docker views stack logs and adapt the table to its own width", () => {
  const view = component("ServerDockerView");
  expect(view).toMatch(/@container docker [^{]+\{\s*\.body\.with-logs \{[^}]*grid-template-rows:/);
  expect(view).toMatch(/@container table-area [^{]+\{[^@]*?\.table-wrap tbody tr \{\s*display: grid/);
});
