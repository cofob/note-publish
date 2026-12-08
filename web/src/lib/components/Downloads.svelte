<script lang="ts">
  import { Button } from "@cofob2/design-system-svelte";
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

<div class="cf-inline np-downloads">
  <Button variant="secondary" loading={busy === "md"} onclick={() => run("md")}>Download .md</Button>
  <Button variant="secondary" loading={busy === "zip"} onclick={() => run("zip")}>Download .zip</Button>
  {#if failed}<span class="cf-text" data-tone="muted">Download failed</span>{/if}
</div>
