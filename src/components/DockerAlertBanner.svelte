<script lang="ts">
  import { alertBody, alertTitle, type ContainerAlert } from "../lib/docker-alerts";
  import { t } from "../lib/locale";

  interface Props {
    alerts: ContainerAlert[];
    onOpenDocker: (serverId: string) => void;
    onDismiss: (key: string) => void;
    onDismissAll: () => void;
  }

  let { alerts, onOpenDocker, onDismiss, onDismissAll }: Props = $props();
</script>

{#if alerts.length > 0}
  <section class="docker-alerts" role="region" aria-label={t("docker.alertsRegionAria")}>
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

<style>
  .docker-alerts {
    display: grid;
    gap: 6px;
    padding: 8px 12px;
    border-bottom: 1px solid var(--border);
    background: var(--surface);
  }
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
    border-radius: 8px;
    border: 1px solid var(--border);
    border-left-width: 3px;
    background: var(--surface-alt);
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
    display: flex;
    justify-content: flex-end;
  }
</style>
