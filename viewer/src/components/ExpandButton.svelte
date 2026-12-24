<script lang="ts">
  let { label, onclick }: { label: string; onclick: () => void } = $props();
</script>

<button class="icon mini" aria-label={label} title={label} {onclick}>
  <svg viewBox="0 0 16 16" width="13" height="13" aria-hidden="true">
    <path d="M9.5 6.5 13.5 2.5M10 2.5H13.5V6M6.5 9.5 2.5 13.5M2.5 10V13.5H6" />
  </svg>
</button>
