<script lang="ts">
  import { Container, Heading, Stack, Text } from "@cofob2/design-system-svelte";
  import { boot } from "$lib/boot";
</script>

<svelte:head><title>{boot.site}</title></svelte:head>

<Container>
  <div class="np-hero">
    <Stack gap="lg" align="start">
      <Heading level={1}>{boot.site}</Heading>
      <Text size="lg" tone="muted">
        Share Obsidian notes and folders with attachments by link. Optional end-to-end encryption, version history
        and Obsidian-flavoured markdown.
      </Text>
      {#if boot.user}
        <div class="cf-inline">
          <a class="cf-button" data-variant="primary" href="/dashboard">Open dashboard</a>
          <a class="cf-button" data-variant="secondary" href="/dashboard/new">New note</a>
        </div>
      {:else}
        <a class="cf-button" data-variant="primary" href="/login" data-sveltekit-reload>Log in to publish</a>
      {/if}
    </Stack>
  </div>
</Container>
