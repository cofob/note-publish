<script lang="ts">
  import { Container } from "@cofob2/design-system-svelte";
  import DiffPage from "$lib/components/DiffPage.svelte";
  import HistoryPage from "$lib/components/HistoryPage.svelte";
  import NotePage from "$lib/components/NotePage.svelte";

  let { data } = $props();
</script>

{#if data.view.view === "note"}
  <NotePage view={data.view} share={data.share} />
{:else}
  <Container size="wide">
    <div class="np-content">
      {#if data.view.view === "history"}
        <HistoryPage view={data.view} />
      {:else}
        <DiffPage view={data.view} />
      {/if}
    </div>
  </Container>
{/if}
