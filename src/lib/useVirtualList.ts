import { computed, onBeforeUnmount, ref, watch, type Ref } from "vue";

/**
 * 轻量虚拟列表（自研，不引第三方 —— 见 AGENTS.md 禁重依赖）。
 * 仅适用于「等高行」场景（控制台输出、行号列表等）。
 *
 * 行高通过 probe 元素实测获取，因此兼容运行时字体缩放（--font-scale），
 * 不必把行高写死成常量；通过 watch 动态观察 viewport/probe，兼容 v-if 条件挂载。
 */
export function useVirtualList(
  count: Ref<number>,
  probe: Ref<HTMLElement | undefined>,
  opts: { overscan?: number; gap?: number; viewport?: Ref<HTMLElement | undefined> } = {},
) {
  const overscan = opts.overscan ?? 8;
  const gap = opts.gap ?? 0;

  const viewport = opts.viewport ?? ref<HTMLElement | undefined>(undefined);
  const scrollTop = ref(0);
  const viewH = ref(0);
  const rowH = ref(18);

  let rowObserver: ResizeObserver | null = null;
  let viewObserver: ResizeObserver | null = null;
  let rowRaf = 0;
  let viewRaf = 0;

  watch(
    probe,
    (el) => {
      if (rowRaf) {
        cancelAnimationFrame(rowRaf);
        rowRaf = 0;
      }
      rowObserver?.disconnect();
      rowObserver = null;
      if (!el) return;
      const measure = () => {
        const h = el.getBoundingClientRect().height;
        if (h > 0 && h !== rowH.value) rowH.value = h;
      };
      measure();
      rowObserver = new ResizeObserver(() => {
        if (rowRaf) return;
        rowRaf = requestAnimationFrame(() => {
          rowRaf = 0;
          measure();
        });
      });
      rowObserver.observe(el);
    },
    { immediate: true },
  );

  watch(
    viewport,
    (el) => {
      if (viewRaf) {
        cancelAnimationFrame(viewRaf);
        viewRaf = 0;
      }
      viewObserver?.disconnect();
      viewObserver = null;
      if (!el) return;
      viewH.value = el.clientHeight || 200;
      scrollTop.value = el.scrollTop;
      viewObserver = new ResizeObserver(() => {
        if (viewRaf) return;
        viewRaf = requestAnimationFrame(() => {
          viewRaf = 0;
          const next = el.clientHeight || 200;
          if (next !== viewH.value) viewH.value = next;
        });
      });
      viewObserver.observe(el);
    },
    { immediate: true },
  );

  onBeforeUnmount(() => {
    if (rowRaf) cancelAnimationFrame(rowRaf);
    if (viewRaf) cancelAnimationFrame(viewRaf);
    rowObserver?.disconnect();
    viewObserver?.disconnect();
  });

  function onScroll() {
    scrollTop.value = viewport.value?.scrollTop ?? 0;
  }

  const stride = computed(() => rowH.value + gap);
  const totalH = computed(() => count.value * stride.value);
  const start = computed(() =>
    Math.max(0, Math.floor(scrollTop.value / stride.value) - overscan),
  );
  const end = computed(() =>
    Math.min(count.value, Math.ceil((scrollTop.value + viewH.value) / stride.value) + overscan),
  );
  /** 渲染区上方的占位高度 */
  const offsetY = computed(() => start.value * stride.value);
  const visibleCount = computed(() => Math.max(0, end.value - start.value));

  return { viewport, onScroll, start, end, offsetY, totalH, visibleCount, rowH };
}
