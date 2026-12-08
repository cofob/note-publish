<script lang="ts">
  import { page } from "$app/state";
  import { Heading, Stack, Table } from "@cofob2/design-system-svelte";
  import { date } from "$lib/api";
  import type { HistoryView } from "$lib/types";

  let { view }: { view: HistoryView } = $props();
  const key = $derived(page.url.hash);
  const base = $derived(`/s/${view.share.slug}`);
</script>

<svelte:head><title>History</title></svelte:head>

<Stack gap="lg">
  <Heading level={1}>Version history</Heading>
  <a class="cf-link" href="{base}{key}">Open the latest version</a>
  <Table label="Versions">
    <thead>
      <tr><th>Version</th><th>Date</th><th>Message</th>{#if view.share.history_mode === "diff"}<th>Changes</th>{/if}</tr>
    </thead>
    <tbody>
      {#each view.versions as v (v.number)}
        <tr>
          <td><a class="cf-link" href="{base}/-/v/{v.number}{key}">v{v.number}</a></td>
          <td>{date(v.created_at)}</td>
          <td>{v.message ?? ""}</td>
          {#if view.share.history_mode === "diff"}
            <td>
              {#if v.number > 1}
                <a class="cf-link" href="{base}/-/diff/{v.number - 1}/{v.number}{key}">Compare with v{v.number - 1}</a>
              {/if}
            </td>
          {/if}
        </tr>
      {/each}
    </tbody>
  </Table>
</Stack>
