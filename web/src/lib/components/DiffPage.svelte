<script lang="ts">
  import { page } from "$app/state";
  import { Alert, EmptyState, Heading, Stack, Text } from "@cofob2/design-system-svelte";
  import { encryptedDiff } from "$lib/encrypted";
  import type { DiffView } from "$lib/types";

  let { view }: { view: DiffView } = $props();
  let files = $state<{ path: string; html: string }[] | null>(null);
  let failed = $state(false);

  $effect(() => {
    if (view.files) {
      files = view.files;
      return;
    }
    files = null;
    encryptedDiff(view.share.slug, page.url.hash.slice(1), view.a, view.b)
      .then((f) => (files = f))
      .catch(() => (failed = true));
  });
</script>

<svelte:head><title>Changes v{view.a} → v{view.b}</title></svelte:head>

<Stack gap="lg">
  <Heading level={1}>Changes v{view.a} → v{view.b}</Heading>
  <a class="cf-link" href="/s/{view.share.slug}/-/history{page.url.hash}">Version history</a>
  {#if failed}
    <Alert tone="danger">Could not decrypt these versions. The link may be incomplete or wrong.</Alert>
  {:else if files === null}
    <Text tone="muted">Decrypting…</Text>
  {:else if files.length === 0}
    <EmptyState title="No text changes between these versions" />
  {:else}
    {#each files as f (f.path)}
      <section class="cf-stack np-diff-file">
        <Heading level={2}>{f.path}</Heading>
        {@html f.html}
      </section>
    {/each}
  {/if}
</Stack>
