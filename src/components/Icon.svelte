<script lang="ts">
  // Small stroke icons (24px grid, 1.75 stroke, currentColor). Decorative: the button around carries the label.
  type Name =
    | "edit"
    | "close"
    | "plus"
    | "search"
    | "chevron"
    | "send"
    | "server"
    | "terminal"
    | "undo"
    | "info"
    | "folder"
    | "file"
    | "link"
    | "settings"
    | "bell"
    | "power"
    | "refresh"
    | "chevrons-left"
    | "chevrons-right"
    | "logs"
    | "arrow-up"
    | "arrow-down"
    | "arrow-up-right"
    | "lock"
    | "unlock"
    | "check"
    | "alert";
  interface Props {
    name: Name;
    size?: number;
  }
  let { name, size = 14 }: Props = $props();

  const PATHS: Record<Name, string> = {
    edit: "M4 20h4L19 9a2.1 2.1 0 0 0-3-3L5 17v3zM14 8l3 3",
    close: "M6 6l12 12M18 6L6 18",
    plus: "M12 5v14M5 12h14",
    search: "M11 4a7 7 0 1 0 0 14 7 7 0 0 0 0-14zM20 20l-4-4",
    chevron: "M6 9l6 6 6-6",
    send: "M5 12h14M13 6l6 6-6 6",
    server: "M4 5h16v6H4zM4 13h16v6H4zM8 8h.01M8 16h.01",
    terminal: "M4 6l5 6-5 6M12 18h8",
    undo: "M9 14L4 9l5-5M4 9h10a6 6 0 0 1 0 12h-3",
    info: "M12 3a9 9 0 1 0 0 18 9 9 0 0 0 0-18zM12 11v5M12 8h.01",
    folder: "M3 6a2 2 0 0 1 2-2h4l2 2h8a2 2 0 0 1 2 2v10a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2z",
    file: "M6 3h8l5 5v13a1 1 0 0 1-1 1H6a1 1 0 0 1-1-1V4a1 1 0 0 1 1-1zM14 3v5h5",
    link: "M10 14a4 4 0 0 1 0-5.7l2-2a4 4 0 0 1 5.7 5.7l-1.5 1.5M14 10a4 4 0 0 1 0 5.7l-2 2a4 4 0 0 1-5.7-5.7l1.5-1.5",
    settings: "M12 15a3 3 0 1 0 0-6 3 3 0 0 0 0 6zM19.4 15a1.65 1.65 0 0 0 .33 1.82l.06.06a2 2 0 1 1-2.83 2.83l-.06-.06a1.65 1.65 0 0 0-1.82-.33 1.65 1.65 0 0 0-1 1.51V21a2 2 0 1 1-4 0v-.09a1.65 1.65 0 0 0-1-1.51 1.65 1.65 0 0 0-1.82.33l-.06.06a2 2 0 1 1-2.83-2.83l.06-.06a1.65 1.65 0 0 0 .33-1.82 1.65 1.65 0 0 0-1.51-1H3a2 2 0 1 1 0-4h.09a1.65 1.65 0 0 0 1.51-1 1.65 1.65 0 0 0-.33-1.82l-.06-.06a2 2 0 1 1 2.83-2.83l.06.06a1.65 1.65 0 0 0 1.82.33h.08a1.65 1.65 0 0 0 1-1.51V3a2 2 0 1 1 4 0v.09a1.65 1.65 0 0 0 1 1.51 1.65 1.65 0 0 0 1.82-.33l.06-.06a2 2 0 1 1 2.83 2.83l-.06.06a1.65 1.65 0 0 0-.33 1.82v.08a1.65 1.65 0 0 0 1.51 1H21a2 2 0 1 1 0 4h-.09a1.65 1.65 0 0 0-1.51 1z",
    bell: "M18 8a6 6 0 0 0-12 0c0 7-3 9-3 9h18s-3-2-3-9M13.7 21a2 2 0 0 1-3.4 0",
    power: "M12 3v8M6.4 6.4a8 8 0 1 0 11.2 0",
    refresh: "M20 11a8 8 0 0 0-14.9-3M4 4v4h4M4 13a8 8 0 0 0 14.9 3M20 20v-4h-4",
    "chevrons-left": "M11 17l-5-5 5-5M18 17l-5-5 5-5",
    "chevrons-right": "M13 17l5-5-5-5M6 17l5-5-5-5",
    logs: "M4 6h16M4 12h16M4 18h10",
    "arrow-up": "M12 19V5M6 11l6-6 6 6",
    "arrow-down": "M12 5v14M6 13l6 6 6-6",
    "arrow-up-right": "M7 17L17 7M8 7h9v9",
    lock: "M5 11h14v10H5zM8 11V7a4 4 0 0 1 8 0v4",
    unlock: "M5 11h14v10H5zM8 11V7a4 4 0 0 1 7.5-2",
    check: "M5 13l4 4L19 7",
    alert: "M12 3L2 20h20L12 3zM12 9v5M12 17h.01",
  };
</script>

<svg
  class="icon"
  width={size}
  height={size}
  viewBox="0 0 24 24"
  fill="none"
  stroke="currentColor"
  stroke-width="1.75"
  stroke-linecap="round"
  stroke-linejoin="round"
  aria-hidden="true"
  focusable="false"
>
  <path d={PATHS[name]} />
</svg>

<style>
  .icon {
    flex-shrink: 0;
    display: block;
  }
</style>
