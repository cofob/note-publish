<script lang="ts">
  import { onMount } from "svelte";
  import type { TreeItem } from "$lib/types";

  let { items, current, href }: { items: TreeItem[]; current: string; href: (h: string) => string } = $props();
  let open = $state(true);
  // On phones the page list starts collapsed above the note.
  onMount(() => {
    if (matchMedia("(max-width: 48rem)").matches) open = false;
  });
</script>

<aside class="np-tree">
  <details class="np-tree-details" bind:open>
    <summary class="np-tree-summary">Pages</summary>
    <nav aria-label="Notes">
      <ul>
        {#each items as item (item.folder ? `dir:${item.name}:${item.depth}` : item.href)}
          <li style="--depth: {item.depth}">
            {#if item.folder}
              <span class="np-tree-folder">{item.name}</span>
            {:else}
              <a
                class="cf-link"
                class:is-active={item.href === current}
                aria-current={item.href === current ? "page" : undefined}
                href={href(item.href)}>{item.name}</a
              >
            {/if}
          </li>
        {/each}
      </ul>
    </nav>
  </details>
</aside>
