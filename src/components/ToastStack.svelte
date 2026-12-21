<script lang="ts">
  import { alertBody, alertTitle, type ContainerAlert } from "../lib/docker-alerts";
  import { toasts, dismiss } from "../lib/toasts";
  import { t } from "../lib/locale";
  import Icon from "./Icon.svelte";

  interface Props {
    alerts: ContainerAlert[];
    onOpenDocker: (serverId: string) => void;
    onDismiss: (key: string) => void;
    onDismissAll: () => void;
  }

  let { alerts, onOpenDocker, onDismiss, onDismissAll }: Props = $props();

  function expire(id: number) {
    return (node: HTMLElement) => {
      let remaining = 5000;
      let started = 0;
      let timer: number | undefined;
      const controller = new AbortController();
      const { signal } = controller;
      function pause() {
        if (timer === undefined) return;
        window.clearTimeout(timer);
        timer = undefined;
        remaining -= performance.now() - started;
      }
      function resume() {
        if (timer !== undefined || node.matches(":hover, :focus-within")) return;
        started = performance.now();
        timer = window.setTimeout(() => dismiss(id), remaining);
      }
      node.addEventListener("pointerenter", pause, { signal });
      node.addEventListener("pointerleave", resume, { signal });
      node.addEventListener("focusin", pause, { signal });
      node.addEventListener("focusout", resume, { signal });
      resume();
      return () => {
        controller.abort();
        window.clearTimeout(timer);
      };
    };
  }
</script>

<section class="toast-stack" aria-label={t("common.notifications")}>
  {#each $toasts as toast (toast.id)}
    <div class={["toast", { error: toast.kind === "error" }]} {@attach toast.kind === "success" ? expire(toast.id) : undefined}>
      <span class="toast-icon" aria-hidden="true"><Icon name={toast.kind === "error" ? "alert" : "check"} size={15} /></span>
      <span role={toast.kind === "error" ? "alert" : "status"}>{toast.text}</span>
      <button type="button" class="btn-ghost toast-close" onclick={() => dismiss(toast.id)} aria-label={t("common.close")}><Icon name="close" size={13} /></button>
    </div>
  {/each}
  {#if alerts.length > 0}
    <section class="docker-alerts" aria-label={t("docker.alertsRegionAria")}>
      <div class="docker-alerts-list">
        {#each alerts as alert (alert.key)}
          <div class={`docker-alert ${alert.kind}`} role="alert">
            <div class="docker-alert-copy">
              <strong>{alertTitle(alert)}</strong>
              <span>{alertBody(alert)}</span>
            </div>
            <div class="docker-alert-actions">
              <button type="button" class="btn-secondary" onclick={() => onOpenDocker(alert.serverId)}>
                {t("docker.alertOpenTab")}
              </button>
              <button type="button" class="btn-ghost" onclick={() => onDismiss(alert.key)} aria-label={t("docker.alertDismiss")}>
                {t("docker.alertDismiss")}
              </button>
            </div>
          </div>
        {/each}
      </div>
      {#if alerts.length > 1}
        <div class="docker-alerts-foot">
          <button type="button" class="btn-ghost" onclick={onDismissAll}>{t("docker.alertDismissAll")}</button>
        </div>
      {/if}
    </section>
  {/if}
</section>

<style>
  .toast-stack {
    position: fixed;
    bottom: 12px;
    right: 12px;
    width: min(390px, calc(100vw - 24px));
    max-height: 48vh;
    overflow-y: auto;
    z-index: 8;
    pointer-events: none;
    display: grid;
    gap: 8px;
    padding: 4px;
    overflow-wrap: anywhere;
  }
  .toast-stack > * { pointer-events: auto; }
  .toast, .docker-alert {
    background: var(--surface);
    border: 1px solid var(--border);
    border-left: 4px solid var(--ok);
    border-radius: var(--radius-xl);
    box-shadow: var(--shadow-md);
  }
  .toast {
    display: grid;
    grid-template-columns: auto minmax(0, 1fr) auto;
    align-items: center;
    gap: 10px;
    padding: 8px 6px 8px 12px;
  }
  .toast-icon { display: inline-flex; align-items: center; color: var(--ok); }
  .toast.error { border-left-color: var(--crit); }
  .toast.error .toast-icon { color: var(--crit); }
  .toast-close { display: inline-flex; align-items: center; justify-content: center; padding: 4px; }
  .docker-alerts,
  .docker-alerts-list {
    display: grid;
    gap: 6px;
  }
  .docker-alert {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 10px;
    flex-wrap: wrap;
    padding: 6px 10px;
    font-size: var(--font-size-sm);
  }
  .docker-alert.unhealthy {
    border-left-color: var(--crit);
  }
  .docker-alert.stopped {
    border-left-color: var(--warn);
  }
  .docker-alert-copy {
    display: flex;
    flex-wrap: wrap;
    align-items: baseline;
    gap: 6px;
  }
  .docker-alert-actions {
    display: flex;
    align-items: center;
    gap: 6px;
  }
  .docker-alerts-foot {
    background: transparent;
    display: flex;
    justify-content: flex-end;
  }
</style>
