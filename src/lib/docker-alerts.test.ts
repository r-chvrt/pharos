import { describe, expect, test } from "bun:test";
import {
  alertBody,
  alertTitle,
  DockerAlertTracker,
  readDockerAlertsEnabled,
  sendLocalContainerNotification,
  writeDockerAlertsEnabled,
  type NotificationLike,
} from "./docker-alerts";
import type { SshDockerContainer } from "./docker-ssh";
import { applyLanguage } from "./locale";

function container(overrides: Partial<SshDockerContainer> = {}): SshDockerContainer {
  return {
    id: "a1b2c3d4e5f6",
    name: "api",
    image: "app:1.0",
    state: "running",
    status: "Up 1 hour (healthy)",
    health: "healthy",
    ...overrides,
  };
}

describe("DockerAlertTracker", () => {
  test("first snapshot establishes baseline without emitting alerts", () => {
    const tracker = new DockerAlertTracker();
    const initial = tracker.observe("srv-1", "prod-1", [
      container({ name: "already-stopped", state: "exited", health: "none" }),
      container({ name: "already-unhealthy", state: "running", health: "unhealthy" }),
      container({ name: "ok-app", state: "running", health: "healthy" }),
    ]);
    expect(initial).toEqual([]);
  });

  test("notifies once when a running container stops and does not repeat while stopped", () => {
    const tracker = new DockerAlertTracker();
    tracker.observe("srv-1", "prod-1", [container({ name: "web", state: "running", health: "healthy" })], 1000);

    const stopped = tracker.observe("srv-1", "prod-1", [container({ name: "web", state: "exited", health: "none" })], 2000);
    expect(stopped).toHaveLength(1);
    expect(stopped[0]).toMatchObject({
      serverId: "srv-1",
      serverLabel: "prod-1",
      containerName: "web",
      kind: "stopped",
      state: "exited",
    });

    // Still stopped on the next polls (even if state changes exited -> dead): no repeat.
    expect(tracker.observe("srv-1", "prod-1", [container({ name: "web", state: "exited", health: "none" })], 3000)).toEqual([]);
    expect(tracker.observe("srv-1", "prod-1", [container({ name: "web", state: "dead", health: "none" })], 4000)).toEqual([]);

    // Recovers to running, then stops again -> alerts again.
    expect(tracker.observe("srv-1", "prod-1", [container({ name: "web", state: "running", health: "healthy" })], 5000)).toEqual([]);
    const stoppedAgain = tracker.observe("srv-1", "prod-1", [container({ name: "web", state: "exited", health: "none" })], 6000);
    expect(stoppedAgain).toHaveLength(1);
    expect(stoppedAgain[0]!.kind).toBe("stopped");
  });

  test("notifies once when a container becomes unhealthy and does not repeat until recovery", () => {
    const tracker = new DockerAlertTracker();
    tracker.observe("srv-1", "prod-1", [container({ name: "db", state: "running", health: "healthy" })], 1000);

    const bad = tracker.observe("srv-1", "prod-1", [container({ name: "db", state: "running", health: "unhealthy" })], 2000);
    expect(bad).toHaveLength(1);
    expect(bad[0]!.kind).toBe("unhealthy");

    // Still unhealthy: no duplicate.
    expect(tracker.observe("srv-1", "prod-1", [container({ name: "db", state: "running", health: "unhealthy" })], 3000)).toEqual([]);

    // Recovers then fails again: alerts again.
    expect(tracker.observe("srv-1", "prod-1", [container({ name: "db", state: "running", health: "healthy" })], 4000)).toEqual([]);
    const badAgain = tracker.observe("srv-1", "prod-1", [container({ name: "db", state: "running", health: "unhealthy" })], 5000);
    expect(badAgain).toHaveLength(1);
    expect(badAgain[0]!.kind).toBe("unhealthy");
  });

  test("resetServer clears baseline so reconnection does not fire stale alerts", () => {
    const tracker = new DockerAlertTracker();
    tracker.observe("srv-1", "prod-1", [container({ name: "web", state: "running" })]);
    tracker.resetServer("srv-1");
    expect(tracker.observe("srv-1", "prod-1", [container({ name: "web", state: "exited", health: "none" })])).toEqual([]);
  });
});

describe("docker alerts persistence and local notification", () => {
  test("enabled by default and persists toggle in storage", () => {
    const store = new Map<string, string>();
    const storage = {
      getItem: (k: string) => store.get(k) ?? null,
      setItem: (k: string, v: string) => {
        store.set(k, v);
      },
    };
    expect(readDockerAlertsEnabled(storage)).toBe(true);
    writeDockerAlertsEnabled(false, storage);
    expect(readDockerAlertsEnabled(storage)).toBe(false);
    writeDockerAlertsEnabled(true, storage);
    expect(readDockerAlertsEnabled(storage)).toBe(true);
  });

  test("sends local notification with translated title, body and deduplication tag", () => {
    applyLanguage("fr");
    const sent: Array<{ title: string; options?: NotificationOptions }> = [];
    class FakeNotification {
      static permission: NotificationPermission = "granted";
      constructor(title: string, options?: NotificationOptions) {
        sent.push({ title, options });
      }
    }
    const alert = {
      key: "srv-1:db:unhealthy",
      serverId: "srv-1",
      serverLabel: "prod-1",
      containerId: "a1b2c3d4e5f6",
      containerName: "db",
      kind: "unhealthy" as const,
      state: "running" as const,
      health: "unhealthy" as const,
      detectedAt: 1000,
    };

    expect(sendLocalContainerNotification(alert, FakeNotification as unknown as NotificationLike)).toBe(true);
    expect(sent).toHaveLength(1);
    expect(sent[0]!.title).toBe(alertTitle(alert));
    expect(sent[0]!.options?.body).toBe(alertBody(alert));
    expect(sent[0]!.options?.tag).toBe("srv-1:db:unhealthy");

    FakeNotification.permission = "denied";
    expect(sendLocalContainerNotification(alert, FakeNotification as unknown as NotificationLike)).toBe(false);
  });
});
