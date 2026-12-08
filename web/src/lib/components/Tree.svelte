<script lang="ts">
  import { onMount } from "svelte";
  import type { TreeItem } from "$lib/types";

  let { items, current, href, title }: { items: TreeItem[]; current: string; href: (h: string) => string; title: string } =
    $props();
  let open = $state(true);
  let collapsed = $state<Record<number, boolean>>({});

  // Items under a collapsed folder are hidden; folders come before their children.
  let visible = $derived.by(() => {
    let hideBelow = Infinity;
    return items
      .map((item, i) => ({ item, i }))
      .filter(({ item, i }) => {
        if (item.depth > hideBelow) return false;
        hideBelow = item.folder && collapsed[i] ? item.depth : Infinity;
        return true;
      });
  });

  // On phones the file list starts collapsed above the note.
  onMount(() => {
    if (matchMedia("(max-width: 48rem)").matches) open = false;
  });
</script>

<aside class="np-tree">
  <details class="np-tree-details" bind:open>
    <summary class="np-tree-summary">{title}</summary>
    <nav aria-label="Notes">
      <ul>
        {#each visible as { item, i } (i)}
          <li style="--depth: {item.depth}">
            {#if item.folder}
              <button
                class="np-tree-item np-tree-folder"
                type="button"
                aria-expanded={!collapsed[i]}
                onclick={() => (collapsed[i] = !collapsed[i])}>{item.name}</button
              >
            {:else}
              <a
                class="np-tree-item"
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
