<template>
  <div class="mv-tree-node">
    <!-- 目录分组节点（左侧有共享父目录但该目录本身无 pom.xml 时自动聚合） -->
    <template v-if="node.kind === 'folder'">
      <div
        class="mv-node mv-folder-head"
        :title="`目录分组：${node.path}（含 ${moduleCount} 个模块）`"
        @click="emit('toggle-mod', node.key)"
      >
        <Icon :name="expanded ? 'chevron-down' : 'chevron-right'" :size="12" class="mv-chev" />
        <Icon :name="expanded ? 'folder-open' : 'folder'" :size="13" class="mv-folder-ic" />
        <span class="mv-mod-title">{{ node.label }}</span>
        <span class="mv-child-cnt">{{ moduleCount }}</span>
      </div>
      <div v-if="expanded" class="mv-tree-children">
        <MavenTreeNode
          v-for="child in node.children"
          :key="child.key"
          :node="child"
          :open-mods="openMods"
          :open-secs="openSecs"
          :open-plugins="openPlugins"
          :mod-deps-map="modDepsMap"
          :mod-deps-loading="modDepsLoading"
          :force-expand="forceExpand"
          @toggle-mod="emit('toggle-mod', $event)"
          @toggle-sec="(r, s) => emit('toggle-sec', r, s)"
          @toggle-plugin="(r, p) => emit('toggle-plugin', r, p)"
          @toggle-deps="emit('toggle-deps', $event)"
          @exec-goal="(m, g, bg, rp) => emit('exec-goal', m, g, bg, rp)"
          @open-pom="emit('open-pom', $event)"
          @show-mod-menu="(e, m) => emit('show-mod-menu', e, m)"
          @show-goal-menu="(e, m, g) => emit('show-goal-menu', e, m, g)"
          @inspect-deps="emit('inspect-deps', $event)"
          @copy="emit('copy', $event)"
        />
      </div>
    </template>

    <!-- Maven 模块节点（含自身生命周期/常用命令/插件/依赖项 + 递归子模块） -->
    <template v-else-if="mod">
      <div
        class="mv-node mv-mod-head"
        :title="`${mod.group_id}:${mod.artifact_id}:${mod.version || '-'}\n路径：${mod.rel_path}`"
        @click="emit('toggle-mod', node.key)"
        @contextmenu.prevent="emit('show-mod-menu', $event, mod)"
      >
        <Icon :name="expanded ? 'chevron-down' : 'chevron-right'" :size="12" class="mv-chev" />
        <span class="mv-m-glyph">m</span>
        <span class="mv-mod-title">{{ mod.artifact_id || mod.rel_path }}</span>
        <span v-if="mod.rel_path === '.'" class="mv-root-tag">(root)</span>
        <span v-if="mod.packaging" class="mv-pkg-tag">{{ mod.packaging }}</span>
        <span v-if="node.children.length" class="mv-child-cnt" :title="`含 ${node.children.length} 个子模块`">
          {{ node.children.length }}
        </span>
        <span v-if="mod.error" class="mv-err-tag" :title="mod.error">异常</span>

        <span class="mv-mod-acts" @click.stop>
          <button
            class="mv-mini-btn"
            title="快速执行 clean install"
            @click="emit('exec-goal', mod, 'clean install')"
          >
            <Icon name="play" :size="11" />
          </button>
          <button class="mv-mini-btn" title="打开 pom.xml" @click="emit('open-pom', mod)">
            <Icon name="file-code" :size="11" />
          </button>
        </span>
      </div>

      <div v-if="expanded" class="mv-tree-children">
        <!-- 1. 生命周期 -->
        <div class="mv-sec">
          <button class="mv-node mv-sec-head" @click="emit('toggle-sec', mod.rel_path, 'lifecycle')">
            <Icon
              :name="isSecOpen('lifecycle') ? 'chevron-down' : 'chevron-right'"
              :size="11"
              class="mv-chev"
            />
            <Icon name="folder" :size="12" class="mv-ic-muted" />
            <span class="mv-sec-name">生命周期</span>
          </button>
          <div v-if="isSecOpen('lifecycle')" class="mv-leaf-list">
            <div
              v-for="lc in LIFECYCLES"
              :key="lc.goal"
              class="mv-leaf"
              :title="`${lc.desc}（点击运行：mvn ${lc.goal}）`"
              @click="emit('exec-goal', mod, lc.goal)"
              @contextmenu.prevent="emit('show-goal-menu', $event, mod, lc.goal)"
            >
              <Icon name="settings" :size="11" class="mv-leaf-ic" />
              <span class="mv-leaf-name">{{ lc.goal }}</span>
              <span class="mv-leaf-desc">{{ lc.desc }}</span>
              <Icon name="play" :size="10" class="mv-leaf-play" />
            </div>
          </div>
        </div>

        <!-- 2. 常用命令 -->
        <div class="mv-sec">
          <button class="mv-node mv-sec-head" @click="emit('toggle-sec', mod.rel_path, 'quick')">
            <Icon
              :name="isSecOpen('quick') ? 'chevron-down' : 'chevron-right'"
              :size="11"
              class="mv-chev"
            />
            <Icon name="zap" :size="12" class="mv-ic-accent" />
            <span class="mv-sec-name">常用命令</span>
          </button>
          <div v-if="isSecOpen('quick')" class="mv-leaf-list">
            <div
              v-for="q in quickGoals"
              :key="q.goal"
              class="mv-leaf"
              :class="{ 'is-featured': q.featured }"
              :title="`${q.desc}（mvn ${q.goal}）`"
              @click="emit('exec-goal', mod, q.goal, q.bg, q.readyPattern)"
              @contextmenu.prevent="emit('show-goal-menu', $event, mod, q.goal)"
            >
              <Icon :name="q.icon" :size="11" class="mv-leaf-ic" />
              <span class="mv-leaf-name">{{ q.label }}</span>
              <span class="mv-leaf-desc">{{ q.desc }}</span>
              <Icon name="play" :size="10" class="mv-leaf-play" />
            </div>
          </div>
        </div>

        <!-- 3. 插件 -->
        <div class="mv-sec">
          <button class="mv-node mv-sec-head" @click="emit('toggle-sec', mod.rel_path, 'plugins')">
            <Icon
              :name="isSecOpen('plugins') ? 'chevron-down' : 'chevron-right'"
              :size="11"
              class="mv-chev"
            />
            <Icon name="wrench" :size="12" class="mv-ic-muted" />
            <span class="mv-sec-name">插件</span>
            <span v-if="plugins.length" class="mv-count-pill">{{ plugins.length }}</span>
          </button>
          <div v-if="isSecOpen('plugins')" class="mv-leaf-list">
            <div v-if="plugins.length === 0" class="mv-sub-empty">pom.xml 未声明显式插件</div>
            <div v-for="pl in plugins" :key="pl.key" class="mv-plugin-wrap">
              <button class="mv-node mv-plugin-head" @click="emit('toggle-plugin', mod.rel_path, pl.key)">
                <Icon
                  :name="isPluginOpen(pl.key) ? 'chevron-down' : 'chevron-right'"
                  :size="10"
                  class="mv-chev"
                />
                <span class="mv-plugin-name">{{ pl.shortName }}</span>
                <span v-if="pl.version" class="mv-plugin-ver">{{ pl.version }}</span>
              </button>
              <div v-if="isPluginOpen(pl.key)" class="mv-plugin-goals">
                <div
                  v-for="pg in pl.goals"
                  :key="pg.goal"
                  class="mv-leaf mv-leaf-sub"
                  :title="`点击运行：mvn ${pg.goal}`"
                  @click="emit('exec-goal', mod, pg.goal, pg.bg, pg.readyPattern)"
                  @contextmenu.prevent="emit('show-goal-menu', $event, mod, pg.goal)"
                >
                  <Icon name="terminal" :size="10" class="mv-leaf-ic" />
                  <span class="mv-leaf-name">{{ pg.goal }}</span>
                  <Icon name="play" :size="10" class="mv-leaf-play" />
                </div>
              </div>
            </div>
          </div>
        </div>

        <!-- 4. 依赖项 -->
        <div class="mv-sec">
          <button class="mv-node mv-sec-head" @click="emit('toggle-deps', mod)">
            <Icon
              :name="isSecOpen('deps') ? 'chevron-down' : 'chevron-right'"
              :size="11"
              class="mv-chev"
            />
            <Icon name="package" :size="12" class="mv-ic-muted" />
            <span class="mv-sec-name">依赖项</span>
            <span v-if="mod.dep_count" class="mv-count-pill">{{ mod.dep_count }}</span>
          </button>
          <div v-if="isSecOpen('deps')" class="mv-dep-box">
            <div class="mv-dep-bar">
              <button class="mv-dep-link" @click="emit('inspect-deps', mod)">
                <Icon name="layers" :size="11" />
                在依赖树中分析冲突
              </button>
            </div>
            <div v-if="modDepsLoading[mod.rel_path]" class="mv-sub-empty">正在读取 pom.xml 依赖…</div>
            <div v-else-if="!(modDepsMap[mod.rel_path]?.length)" class="mv-sub-empty">无直接声明的依赖</div>
            <div
              v-for="(d, i) in modDepsMap[mod.rel_path] || []"
              :key="i"
              class="mv-dep-row"
              :title="`点击复制坐标：${d.group_id}:${d.artifact_id}:${d.version || ''}`"
              @click="emit('copy', `${d.group_id}:${d.artifact_id}${d.version ? ':' + d.version : ''}`)"
            >
              <span class="mv-dep-a">{{ d.artifact_id }}</span>
              <span class="mv-dep-v">{{ d.version || "managed" }}</span>
              <span v-if="d.scope && d.scope !== 'compile'" class="mv-scope">{{ d.scope }}</span>
            </div>
          </div>
        </div>

        <!-- 5. 子模块（紧跟在依赖项下方，对标 IDEA Maven 父子层次结构） -->
        <MavenTreeNode
          v-for="child in node.children"
          :key="child.key"
          :node="child"
          :open-mods="openMods"
          :open-secs="openSecs"
          :open-plugins="openPlugins"
          :mod-deps-map="modDepsMap"
          :mod-deps-loading="modDepsLoading"
          :force-expand="forceExpand"
          @toggle-mod="emit('toggle-mod', $event)"
          @toggle-sec="(r, s) => emit('toggle-sec', r, s)"
          @toggle-plugin="(r, p) => emit('toggle-plugin', r, p)"
          @toggle-deps="emit('toggle-deps', $event)"
          @exec-goal="(m, g, bg, rp) => emit('exec-goal', m, g, bg, rp)"
          @open-pom="emit('open-pom', $event)"
          @show-mod-menu="(e, m) => emit('show-mod-menu', e, m)"
          @show-goal-menu="(e, m, g) => emit('show-goal-menu', e, m, g)"
          @inspect-deps="emit('inspect-deps', $event)"
          @copy="emit('copy', $event)"
        />
      </div>
    </template>
  </div>
</template>

<script setup lang="ts">
import { computed } from "vue";
import Icon from "../common/Icon.vue";
import type { PomDep, PomModuleNode } from "../../types";
import {
  LIFECYCLES,
  countModules,
  pluginsFor,
  quickGoalsFor,
  type MavenTreeNode as TreeNodeData,
} from "./mavenTree";

defineOptions({ name: "MavenTreeNode" });

const props = defineProps<{
  node: TreeNodeData;
  openMods: Set<string>;
  openSecs: Set<string>;
  openPlugins: Set<string>;
  modDepsMap: Record<string, PomDep[]>;
  modDepsLoading: Record<string, boolean>;
  forceExpand?: boolean;
}>();

const emit = defineEmits<{
  "toggle-mod": [key: string];
  "toggle-sec": [rel: string, sec: string];
  "toggle-plugin": [rel: string, plKey: string];
  "toggle-deps": [mod: PomModuleNode];
  "exec-goal": [mod: PomModuleNode, goal: string, bg?: boolean, readyPattern?: string];
  "open-pom": [mod: PomModuleNode];
  "show-mod-menu": [ev: MouseEvent, mod: PomModuleNode];
  "show-goal-menu": [ev: MouseEvent, mod: PomModuleNode, goal: string];
  "inspect-deps": [mod: PomModuleNode];
  copy: [text: string];
}>();

const mod = computed(() => props.node.module);
const moduleCount = computed(() => countModules(props.node));
const expanded = computed(
  () =>
    props.openMods.has(props.node.key) ||
    (!!props.forceExpand && props.node.children.length > 0),
);
const quickGoals = computed(() => (mod.value ? quickGoalsFor(mod.value) : []));
const plugins = computed(() => (mod.value ? pluginsFor(mod.value) : []));

function isSecOpen(sec: string): boolean {
  return !!mod.value && props.openSecs.has(`${mod.value.rel_path}::${sec}`);
}

function isPluginOpen(plKey: string): boolean {
  return !!mod.value && props.openPlugins.has(`${mod.value.rel_path}::${plKey}`);
}
</script>

<style scoped>
.mv-tree-node {
  min-width: 0;
}
.mv-tree-children {
  margin-left: 12px;
  padding-left: 6px;
  border-left: 1px solid var(--background-modifier-border);
}
.mv-node {
  width: 100%;
  display: flex;
  align-items: center;
  gap: 5px;
  padding: 4px 8px 4px 6px;
  text-align: left;
  color: var(--text-normal);
  border-radius: var(--radius-s);
  cursor: pointer;
  transition: background var(--anim-hover), transform var(--anim-press);
}
.mv-node:hover {
  background: var(--background-modifier-hover);
}
.mv-chev {
  color: var(--text-faint);
  flex-shrink: 0;
}
.mv-folder-ic {
  color: var(--text-accent);
  flex-shrink: 0;
}
.mv-ic-muted {
  color: var(--text-muted);
  flex-shrink: 0;
}
.mv-ic-accent {
  color: var(--interactive-accent);
  flex-shrink: 0;
}
.mv-folder-head,
.mv-mod-head {
  font-size: var(--font-ui-size);
}
.mv-m-glyph {
  width: 16px;
  height: 16px;
  display: inline-flex;
  align-items: center;
  justify-content: center;
  border-radius: 3px;
  background: var(--background-modifier-active-hover);
  color: var(--interactive-accent);
  font-family: var(--font-mono);
  font-style: italic;
  font-weight: 700;
  font-size: 11px;
  flex-shrink: 0;
}
.mv-mod-title {
  font-weight: 600;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}
.mv-root-tag {
  font-size: var(--font-ui-smaller);
  color: var(--text-faint);
  flex-shrink: 0;
}
.mv-pkg-tag {
  font-size: 11px;
  padding: 0 5px;
  border-radius: 3px;
  border: 1px solid var(--background-modifier-border);
  color: var(--text-faint);
  flex-shrink: 0;
}
.mv-child-cnt {
  font-size: 10px;
  padding: 0 5px;
  border-radius: 8px;
  background: var(--background-modifier-hover);
  color: var(--text-muted);
  flex-shrink: 0;
}
.mv-err-tag {
  font-size: var(--font-ui-smaller);
  color: var(--text-error);
  flex-shrink: 0;
}
.mv-mod-acts {
  margin-left: auto;
  display: inline-flex;
  gap: 2px;
  opacity: 0;
  transition: opacity var(--anim-hover);
}
.mv-mod-head:hover .mv-mod-acts {
  opacity: 1;
}
.mv-mini-btn {
  width: 22px;
  height: 22px;
  display: inline-flex;
  align-items: center;
  justify-content: center;
  border-radius: var(--radius-s);
  color: var(--text-muted);
  transition: background var(--anim-hover), color var(--anim-hover), transform var(--anim-press);
}
.mv-mini-btn:hover {
  background: var(--background-modifier-active-hover);
  color: var(--text-normal);
}
.mv-sec-head {
  padding: 4px 6px;
  font-size: var(--font-ui-size);
  color: var(--text-muted);
}
.mv-sec-head:hover {
  color: var(--text-normal);
}
.mv-sec-name {
  font-size: var(--font-ui-size);
}
.mv-count-pill {
  margin-left: auto;
  font-size: var(--font-ui-smaller);
  color: var(--text-faint);
}
.mv-leaf-list {
  padding-left: 16px;
}
.mv-leaf {
  display: flex;
  align-items: center;
  gap: 6px;
  padding: 4px 8px 4px 6px;
  border-radius: var(--radius-s);
  cursor: pointer;
  font-size: var(--font-ui-size);
  color: var(--text-normal);
  transition: background var(--anim-hover), transform var(--anim-press);
}
.mv-leaf:hover {
  background: var(--background-modifier-hover);
}
.mv-leaf.is-featured .mv-leaf-name {
  color: var(--interactive-accent);
  font-weight: 600;
}
.mv-leaf-ic {
  color: var(--text-faint);
  flex-shrink: 0;
}
.mv-leaf.is-featured .mv-leaf-ic {
  color: var(--interactive-accent);
}
.mv-leaf-name {
  font-family: var(--font-mono);
  font-size: var(--font-ui-size);
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}
.mv-leaf-desc {
  margin-left: auto;
  font-size: var(--font-ui-smaller);
  color: var(--text-faint);
  white-space: nowrap;
  flex-shrink: 0;
}
.mv-leaf-play {
  color: var(--interactive-accent);
  opacity: 0;
  flex-shrink: 0;
  transition: opacity var(--anim-hover);
}
.mv-leaf:hover .mv-leaf-play {
  opacity: 1;
}
.mv-plugin-head {
  padding: 4px 6px;
  font-size: var(--font-ui-size);
}
.mv-plugin-name {
  font-family: var(--font-mono);
  font-size: var(--font-ui-smaller);
  color: var(--text-normal);
}
.mv-plugin-ver {
  margin-left: auto;
  font-family: var(--font-mono);
  font-size: 11px;
  color: var(--text-faint);
}
.mv-plugin-goals {
  padding-left: 14px;
}
.mv-leaf-sub {
  font-size: var(--font-ui-smaller);
}
.mv-dep-box {
  padding-left: 16px;
  padding-right: 6px;
}
.mv-dep-bar {
  padding: 2px 0 5px;
}
.mv-dep-link {
  display: inline-flex;
  align-items: center;
  gap: 5px;
  height: 26px;
  padding: 0 9px;
  border-radius: var(--radius-s);
  border: 1px solid var(--background-modifier-border);
  background: var(--background-primary);
  color: var(--interactive-accent);
  font-size: var(--font-ui-smaller);
  transition: background var(--anim-hover), transform var(--anim-press);
}
.mv-dep-link:hover {
  background: var(--background-modifier-hover);
}
.mv-dep-row {
  display: flex;
  align-items: center;
  gap: 6px;
  padding: 3px 6px;
  border-radius: var(--radius-s);
  font-size: var(--font-ui-smaller);
  cursor: pointer;
}
.mv-dep-row:hover {
  background: var(--background-modifier-hover);
}
.mv-dep-a {
  font-family: var(--font-mono);
  color: var(--text-normal);
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
  flex: 1;
  min-width: 0;
}
.mv-dep-v {
  font-family: var(--font-mono);
  font-size: 11px;
  color: var(--text-faint);
  flex-shrink: 0;
}
.mv-scope {
  font-size: 10px;
  color: var(--text-faint);
  padding: 0 4px;
  border: 1px solid var(--background-modifier-border);
  border-radius: 3px;
  flex-shrink: 0;
}
.mv-sub-empty {
  padding: 5px 6px;
  font-size: var(--font-ui-smaller);
  color: var(--text-faint);
}
.mv-mini-btn:active,
.mv-dep-link:active,
.mv-leaf:active {
  transform: scale(0.96);
}
@media (hover: none) {
  .mv-mini-btn:active,
  .mv-dep-link:active,
  .mv-leaf:active {
    transform: none;
  }
  .mv-mod-acts {
    opacity: 1;
  }
}
</style>
