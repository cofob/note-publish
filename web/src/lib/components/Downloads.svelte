<script lang="ts">
  import { IconButton } from "@cofob2/design-system-svelte";
  import { downloadNote, downloadZip, type ShareFiles } from "$lib/download";

  let { files, noteId }: { files: ShareFiles; noteId: string } = $props();
  let busy = $state<"md" | "zip" | null>(null);
  let failed = $state(false);

  async function run(kind: "md" | "zip") {
    busy = kind;
    failed = false;
    try {
      await (kind === "md" ? downloadNote(files, noteId) : downloadZip(files));
    } catch (e) {
      console.error(e);
      failed = true;
    } finally {
      busy = null;
    }
  }
</script>

<div class="np-downloads">
  {#if failed}<span class="cf-text" data-tone="muted">Download failed</span>{/if}
  <IconButton label="Download this note (.md)" variant="ghost" size="sm" loading={busy === "md"} onclick={() => run("md")}>
    <svg class="np-icon" viewBox="0 0 24 24">
      <path d="M15 2H6a2 2 0 0 0-2 2v16a2 2 0 0 0 2 2h12a2 2 0 0 0 2-2V7Z" /><path d="M14 2v4a2 2 0 0 0 2 2h4" /><path d="M12 18v-6" /><path
        d="m9 15 3 3 3-3"
      />
    </svg>
  </IconButton>
  <IconButton label="Download everything (.zip)" variant="ghost" size="sm" loading={busy === "zip"} onclick={() => run("zip")}>
    <svg class="np-icon" viewBox="0 0 24 24">
      <path d="M21 15v4a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2v-4" /><path d="M7 10l5 5 5-5" /><path d="M12 15V3" />
    </svg>
  </IconButton>
</div>
