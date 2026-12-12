<template>
  <div class="emd-modal-bg" @click.self="close" @mousedown="closePopovers">
    <div class="emd-modal rc-modal" role="dialog" aria-modal="true" :aria-label="t('rc.title')">
      <!-- 顶栏 -->
      <div class="rc-head">
        <Icon name="sliders" :size="14" class="rc-head-icon" />
        <span class="rc-head-title">{{ t("rc.title") }}</span>
        <button class="emd-btn rc-modules-btn" :aria-pressed="showModules" @click="showModules = !showModules">
          <Icon name="layout-grid" :size="14" />
          {{ showModules ? t("rc.backConfigs") : t("rc.services") }}
          <span v-if="!showModules && catalog.length">{{ catalog.length }}</span>
        </button>
        <button class="rc-close" :title="t('c.close')" @click="close">
          <Icon name="x" :size="14" />
        </button>
      </div>

      <!-- 主体：左配置树 + 右表单（对齐 IDEA 运行/调试配置） -->
      <div class="rc-body">
        <aside class="rc-side">
          <div class="rc-side-bar">
            <button class="rc-icon-btn" :title="t('rc.addMaven')" @click="addConfig('maven')">
              <Icon name="plus" :size="13" />
            </button>
            <button
              class="rc-icon-btn"
              :disabled="!active"
              :title="t('rc.delete')"
              @click="removeActive"
            >
              <Icon name="minus" :size="13" />
            </button>
            <button
              class="rc-icon-btn"
              :disabled="!active"
              :title="t('rc.duplicate')"
              @click="duplicateActive"
            >
              <Icon name="copy" :size="13" />
            </button>
            <button class="rc-icon-btn" :title="t('rc.addCmd')" @click="addConfig('command')">
              <Icon name="terminal" :size="13" />
            </button>
            <div class="rc-side-spacer" />
            <button
              class="rc-mini-btn"
              :disabled="discovering"
              :title="t('rc.autoDiscoverTip')"
              @click="autoDiscover"
            >
              <Icon name="zap" :size="12" />
              <span>{{ t("rc.autoDiscover") }}</span>
            </button>
            <button
              class="rc-mini-btn"
              :disabled="importing"
              :title="t('rc.importIdea')"
              @click="importFromIdea"
            >
              <Icon name="download" :size="12" />
              <span>.idea</span>
            </button>
          </div>

          <div class="rc-list">
            <template v-for="group in grouped" :key="group.kind">
              <div class="rc-group-title">
                <Icon :name="group.kind === 'maven' ? 'package' : 'terminal'" :size="12" />
                <span>{{ group.label }}</span>
              </div>
              <button
                v-for="item in group.items"
                :key="item.id"
                class="rc-item"
                :class="{ 'is-active': item.id === activeId }"
                @click="selectDraft(item.id)"
              >
                <Icon
                  :name="item.kind === 'maven' ? 'package' : 'terminal'"
                  :size="13"
                  class="rc-item-icon"
                />
                <span class="rc-item-name">{{ item.name || t("nn.untitled") }}</span>
              </button>
            </template>
            <div v-if="drafts.length === 0" class="rc-list-empty">
              {{ t("rc.empty") }}
            </div>
          </div>
        </aside>

        <section v-if="showModules" class="rc-form rc-catalog">
          <div class="rc-catalog-tools">
            <input v-model="search" type="search" class="rc-input" :placeholder="t('rc.searchModules')" />
            <button class="emd-btn" :disabled="scanning" @click="rescan">
              <Icon name="refresh-cw" :size="13" />{{ t("tp2.refresh") }}
            </button>
          </div>
          <p v-if="scanning" role="status">{{ t("rc.scanning") }}</p>
          <p v-if="project.error" role="alert">{{ project.error }}</p>
          <p v-if="project.model?.truncated" role="status">{{ t("rc.partialScan") }}</p>
          <p v-if="!scanning && !filtered.length">{{ t("rc.noModules") }}</p>
          <article v-for="item in filtered" :key="item.kind + '/' + item.path" class="rc-module">
            <div class="rc-module-title">
              <Icon :name="item.role === 'library' ? 'package' : 'terminal'" :size="14" />
              <strong>{{ item.name }}</strong>
              <span>{{ item.framework }} · {{ t("rc.role." + item.role) }}</span>
              <span v-if="item.port" :class="{ 'rc-conflict': conflicts.has(item.port) }">
                {{ item.port }} {{ conflicts.has(item.port) ? t("rc.samePort") : "" }}
              </span>
            </div>
            <code>{{ item.path || "." }}</code>
            <div v-if="item.dependencies.length" class="rc-dependencies">
              <Icon name="layers" :size="12" />
              <button v-for="dep in item.dependencies" :key="dep" class="emd-btn emd-btn-sm"
                @click="search = dep">{{ dep }}</button>
            </div>
            <button v-for="task in item.tasks" :key="task.action" class="rc-task"
              @click="addTask(item, task)">
              <span>{{ t("rc.task." + task.action) }}</span>
              <code>{{ task.command }}</code>
              <Icon :name="findDraft(item, task) ? 'pencil' : 'plus'" :size="13" />
            </button>
          </article>
        </section>
        <section v-else-if="active" class="rc-form">
          <!-- 名称 & 类型 -->
          <div class="rc-row">
            <label class="rc-label">{{ t("rc.name") }}</label>
            <input v-model="active.name" type="text" class="rc-input" />
          </div>
          <div class="rc-row">
            <label class="rc-label">{{ t("rc.kind") }}</label>
            <div class="rc-seg">
              <button
                class="rc-seg-btn"
                :class="{ 'is-on': active.kind === 'maven' }"
                @click="active.kind = 'maven'"
              >
                {{ t("rc.kindMaven") }}
              </button>
              <button
                class="rc-seg-btn"
                :class="{ 'is-on': active.kind === 'command' }"
                @click="active.kind = 'command'"
              >
                {{ t("rc.kindCmd") }}
              </button>
            </div>
          </div>

          <!-- 运行区：命令行 / 工作目录（自动识别 + 文件夹浏览）/ Profiles -->
          <div class="rc-sec-title">{{ t("rc.run") }}</div>
          <div class="rc-row">
            <label class="rc-label">{{ t("rc.command") }}</label>
            <input
              v-model="active.command"
              type="text"
              class="rc-input rc-mono"
              :placeholder="t('rc.commandPh')"
            />
          </div>

          <div class="rc-row rc-row-top">
            <label class="rc-label rc-label-top">{{ t("rc.workdir") }}</label>
            <div class="rc-col">
              <div ref="dirBoxRef" class="rc-dir-wrap">
                <input
                  v-model="active.working_dir"
                  type="text"
                  class="rc-dir-input rc-mono"
                  :placeholder="t('rc.workdirRoot')"
                  @focus="openModMenuIfEmpty"
                />
                <button
                  v-if="store.modules.length"
                  type="button"
                  class="rc-dir-btn"
                  :title="tf('rc.detectedMods', { n: store.modules.length })"
                  @mousedown.stop
                  @click="toggleModMenu"
                >
                  <Icon name="chevron-down" :size="13" />
                </button>
                <button
                  type="button"
                  class="rc-dir-btn"
                  :title="t('rc.pickFolder')"
                  @click="browseWorkDir"
                >
                  <Icon name="folder" :size="13" />
                </button>
              </div>
              <!-- 自动识别到的模块摘要条 -->
              <div v-if="matchedModule" class="rc-mod-meta">
                <span class="rc-tag is-accent">{{ moduleKindBadge(matchedModule) }}</span>
                <span class="rc-mod-coord rc-mono">
                  {{ matchedModule.group_id ? `${matchedModule.group_id}:` : "" }}{{ matchedModule.artifact_id || matchedModule.name }}
                </span>
                <span v-if="matchedModule.workspace_deps.length" class="rc-tag is-ok">
                  {{ matchedModule.workspace_deps.length }} 依赖
                </span>
              </div>
            </div>
          </div>

          <div v-if="active.kind === 'maven'" class="rc-row rc-row-top">
            <label class="rc-label rc-label-top">{{ t("rc.profiles") }}</label>
            <div class="rc-col">
              <input
                v-model="active.profiles"
                type="text"
                class="rc-input rc-mono"
                placeholder="dev -test"
              />
              <div v-if="matchedModule?.profiles.length" class="rc-prof-chips">
                <span class="rc-hint">{{ t("rc.detectedProfiles") }}</span>
                <button
                  v-for="p in matchedModule.profiles"
                  :key="p"
                  type="button"
                  class="rc-prof-chip"
                  :class="{ 'is-on': hasProfile(p) }"
                  @click="toggleProfile(p)"
                >
                  {{ p }}
                </button>
              </div>
              <span v-else class="rc-hint">{{ t("rc.profilesHint") }}</span>
            </div>
          </div>

          <!-- 启动行为 -->
          <div class="rc-checks">
            <label class="rc-check">
              <input v-model="active.open_console" type="checkbox" />
              <span>{{ t("rc.openConsole") }}</span>
            </label>
            <label class="rc-check">
              <input v-model="active.background" type="checkbox" />
              <span>{{ t("rc.background") }}</span>
            </label>
          </div>

          <!-- Maven 选项（可折叠） -->
          <template v-if="active.kind === 'maven'">
            <button class="rc-fold" @click="mavenOpen = !mavenOpen">
              <Icon :name="mavenOpen ? 'chevron-down' : 'chevron-right'" :size="12" />
              <span>{{ t("rc.mavenOpts") }}</span>
            </button>
            <div v-if="mavenOpen" class="rc-fold-body">
              <div class="rc-checks">
                <label class="rc-check">
                  <input v-model="active.offline" type="checkbox" />
                  <span>{{ t("rc.offline") }}</span>
                </label>
              </div>
              <div class="rc-row">
                <label class="rc-label">{{ t("rc.settingsXml") }}</label>
                <input
                  v-model="active.maven_settings"
                  type="text"
                  class="rc-input rc-mono"
                  placeholder="留空自动继承 .idea 或默认 settings.xml"
                />
              </div>
              <div class="rc-row">
                <label class="rc-label">本地仓库路径</label>
                <input
                  v-model="active.maven_repo_local"
                  type="text"
                  class="rc-input rc-mono"
                  placeholder="留空自动继承 .idea 或默认 ~/.m2/repository"
                />
              </div>
              <div class="rc-row">
                <label class="rc-label">{{ t("rc.extraArgs") }}</label>
                <input
                  v-model="active.maven_args"
                  type="text"
                  class="rc-input rc-mono"
                  placeholder="-U -Dmaven.javadoc.skip=true"
                />
              </div>
            </div>
          </template>

          <!-- Java 选项（对齐 IDEA 截图：折叠标题 + 右侧「修改 ∨」菜单 + 胶囊标签） -->
          <div class="rc-fold-head">
            <button class="rc-fold-toggle" @click="javaOpen = !javaOpen">
              <Icon :name="javaOpen ? 'chevron-down' : 'chevron-right'" :size="12" />
              <span>{{ t("rc.javaOpts") }}</span>
            </button>
            <button
              ref="modifyBtnRef"
              type="button"
              class="rc-modify-btn"
              @mousedown.stop
              @click="toggleModifyMenu"
            >
              <span>{{ t("rc.modify") }}</span>
              <Icon name="chevron-down" :size="11" />
            </button>
          </div>

          <div v-if="javaOpen" class="rc-fold-body">
            <!-- JRE 选择区 -->
            <template v-if="showJre">
              <label class="rc-check">
                <input v-model="active.inherit_jdk" type="checkbox" />
                <span>{{ t("rc.inheritJdk") }}</span>
              </label>
              <div v-if="!active.inherit_jdk" class="rc-row">
                <label class="rc-label">{{ t("rc.jre") }}</label>
                <div class="rc-col">
                  <select v-model="active.jdk_path" class="rc-select">
                    <option value="">{{ t("rc.jreAuto") }}</option>
                    <option v-for="j in store.jdks" :key="j.home" :value="j.home">
                      {{ j.name }}
                    </option>
                  </select>
                  <input
                    v-model="active.jdk_path"
                    type="text"
                    class="rc-input rc-mono"
                    placeholder="C:\Users\...\.jdks\temurin-1.8"
                  />
                </div>
              </div>
            </template>

            <!-- IDEA 风格布尔选项胶囊：解析工作区工件(W) / 跳过测试(T) -->
            <div v-if="active.kind === 'maven' && (active.resolve_workspace_artifacts || active.skip_tests)" class="rc-pills">
              <span v-if="active.resolve_workspace_artifacts" class="rc-pill">
                <span>{{ t("rc.optResolveWs") }}(W)</span>
                <button
                  type="button"
                  class="rc-pill-x"
                  :title="t('c.delete')"
                  @click="active.resolve_workspace_artifacts = false"
                >
                  <Icon name="x" :size="11" />
                </button>
              </span>
              <span v-if="active.skip_tests" class="rc-pill">
                <span>{{ t("rc.optSkipTests") }}(T)</span>
                <button
                  type="button"
                  class="rc-pill-x"
                  :title="t('c.delete')"
                  @click="active.skip_tests = false"
                >
                  <Icon name="x" :size="11" />
                </button>
              </span>
            </div>

            <!-- 解析工作区工件实时联动提示（兼容多包结构项目） -->
            <div v-if="active.kind === 'maven' && active.resolve_workspace_artifacts" class="rc-ws-deps">
              <Icon name="layers" :size="12" class="rc-ws-deps-ic" />
              <span v-if="matchedModule?.workspace_deps.length">
                {{
                  tf("rc.wsDepsFound", {
                    n: matchedModule.workspace_deps.length,
                    list: matchedModule.workspace_deps.join("、"),
                  })
                }}
              </span>
              <span v-else class="rc-ws-deps-dim">{{ t("rc.wsDepsNone") }}</span>
            </div>

            <!-- VM 选项（通过「修改 ∨」勾选或非空时展示） -->
            <div v-if="showVm" class="rc-row">
              <label class="rc-label">{{ t("rc.vmOpts") }}</label>
              <input
                v-model="active.vm_options"
                type="text"
                class="rc-input rc-mono"
                placeholder="-Xms512m -Xmx2048m"
              />
            </div>

            <!-- 属性 (-Dkey=value)（通过「修改 ∨」勾选或非空时展示） -->
            <div v-if="showProps" class="rc-row rc-row-top">
              <label class="rc-label rc-label-top">{{ t("rc.props") }}</label>
              <textarea
                v-model="propsText"
                class="rc-textarea rc-mono"
                rows="2"
                :placeholder="t('rc.propsPh')"
                @change="syncPropsFromText"
              />
            </div>

            <!-- 环境变量（通过「修改 ∨」勾选或非空时展示） -->
            <div v-if="showEnv" class="rc-row rc-row-top">
              <label class="rc-label rc-label-top">{{ t("rc.env") }}</label>
              <textarea
                v-model="envText"
                class="rc-textarea rc-mono"
                rows="2"
                placeholder="SPRING_PROFILES_ACTIVE=dev"
                @change="syncEnvFromText"
              />
            </div>
          </div>

          <!-- JRebel 热部署与调试区 -->
          <button class="rc-fold" @click="jrebelOpen = !jrebelOpen">
            <Icon :name="jrebelOpen ? 'chevron-down' : 'chevron-right'" :size="12" />
            <span>{{ t("rc.jrebelSec") }}</span>
            <span
              class="rc-jr-pill"
              :class="store.jrebel?.found ? 'is-ok' : 'is-miss'"
            >
              {{ store.jrebel?.found ? t("rc.jrebelReady") : t("rc.jrebelMiss") }}
            </span>
          </button>
          <div v-if="jrebelOpen" class="rc-fold-body">
            <div class="rc-jr-status">
              <Icon
                :name="store.jrebel?.found ? 'check' : 'alert-triangle'"
                :size="13"
                :class="store.jrebel?.found ? 'rc-ok' : 'rc-warn'"
              />
              <span class="rc-jr-path" :title="store.jrebel?.agent_path || store.jrebel?.error">
                {{
                  store.jrebel?.found
                    ? `${store.jrebel.source} · ${store.jrebel.agent_path}`
                    : store.jrebel?.error || t("rc.jrebelMiss")
                }}
              </span>
              <button class="emd-btn emd-btn-sm" @click="store.detectJRebel()">
                {{ t("rc.jrebelRefresh") }}
              </button>
            </div>
            <div class="rc-jr-actions">
              <label class="rc-check">
                <input v-model="active.auto_rebel_xml" type="checkbox" />
                <span>{{ t("rc.autoRebelXml") }}</span>
              </label>
              <button class="emd-btn emd-btn-sm" @click="generateRebelXml">
                <Icon name="file-plus" :size="12" />
                <span>{{ t("rc.genRebelXml") }}</span>
              </button>
            </div>
            <div class="rc-row">
              <label class="rc-label">{{ t("rc.debugPort") }}</label>
              <input v-model.number="active.debug_port" type="number" class="rc-input rc-port" min="1024" max="65535" />
            </div>
            <div class="rc-row">
              <label class="rc-label">{{ t("rc.readyPat") }}</label>
              <input
                v-model="active.ready_pattern"
                type="text"
                class="rc-input rc-mono"
                placeholder="Started .* in |Tomcat started on port"
              />
            </div>
          </div>
        </section>

        <section v-else class="rc-form rc-form-empty">
          <Icon name="sliders" :size="28" class="rc-empty-icon" />
          <p>{{ t("rc.empty") }}</p>
          <div class="rc-empty-btns">
            <button class="emd-btn emd-btn-accent" @click="autoDiscover">
              <Icon name="zap" :size="13" /> {{ t("rc.autoDiscover") }}
            </button>
            <button class="emd-btn" @click="addConfig('maven')">
              <Icon name="plus" :size="13" /> {{ t("rc.addMaven") }}
            </button>
            <button class="emd-btn" @click="importFromIdea">
              <Icon name="download" :size="13" /> {{ t("rc.importIdea") }}
            </button>
          </div>
        </section>
      </div>

      <!-- 底栏：启动模式快速入口（含 JRebel Debug）+ 确定 / 取消 / 应用 -->
      <div class="rc-foot">
        <div v-if="active && !showModules" class="rc-launch-split">
          <button class="emd-btn rc-launch-btn" @click="saveAndLaunch(launchMode)">
            <Icon :name="launchIcon(launchMode)" :size="13" />
            <span>{{ launchLabel(launchMode) }}</span>
          </button>
          <select v-model="launchMode" class="rc-launch-select" :aria-label="t('rc.run')">
            <option value="jrebel_debug">{{ t("rc.jrebelDebug") }}</option>
            <option value="jrebel">{{ t("rc.jrebelRun") }}</option>
            <option value="run">{{ t("rc.run") }}</option>
            <option value="debug">{{ t("rc.debug") }}</option>
          </select>
        </div>
        <div class="rc-foot-spacer" />
        <button class="emd-btn emd-btn-accent" @click="onOk">{{ t("c.confirm") }}</button>
        <button class="emd-btn" @click="close">{{ t("c.cancel") }}</button>
        <button class="emd-btn" @click="onApply">{{ t("rc.apply") }}</button>
      </div>
    </div>

    <!-- 自动识别模块下拉列表（Teleport 逃出弹窗滚动裁剪） -->
    <Teleport to="body">
      <div v-if="modMenuOpen" class="rc-pop rc-mod-pop" :style="modMenuPos" @mousedown.stop>
        <button
          class="rc-pop-row"
          :class="{ 'is-sel': !active?.working_dir }"
          @click="applyModule(null)"
        >
          <Icon name="folder" :size="13" />
          <span class="rc-pop-main">{{ t("rc.workdirRoot") }}</span>
          <span class="rc-pop-sub">.</span>
        </button>
        <div class="rc-pop-sep" />
        <button
          v-for="m in store.modules"
          :key="m.rel_path || '.'"
          class="rc-pop-row"
          :class="{ 'is-sel': normRel(active?.working_dir ?? '') === normRel(m.rel_path) }"
          @click="applyModule(m)"
        >
          <Icon :name="m.suggested_goal ? 'rocket' : 'package'" :size="13" class="rc-pop-ic" />
          <div class="rc-pop-col">
            <div class="rc-pop-line">
              <span class="rc-pop-main">{{ m.name }}</span>
              <span class="rc-tag" :class="m.suggested_goal ? 'is-accent' : ''">{{ moduleKindBadge(m) }}</span>
              <span v-if="m.workspace_deps.length" class="rc-tag is-ok">{{ m.workspace_deps.length }} 依赖</span>
            </div>
            <span class="rc-pop-sub rc-mono">{{ m.rel_path || "." }}</span>
          </div>
        </button>
      </div>

      <!-- IDEA 风格 Java 选项「修改 ∨」菜单 -->
      <div v-if="modifyMenuOpen && active" class="rc-pop rc-mod-opts" :style="modifyMenuPos" @mousedown.stop>
        <div class="rc-pop-title">{{ t("rc.addJavaOpts") }}</div>
        <button class="rc-pop-row" @click="toggleOpt('jre')">
          <Icon :name="showJre ? 'check' : 'minus'" :size="12" :class="showJre ? 'rc-ok' : 'rc-dim'" />
          <span class="rc-pop-main">JRE</span>
          <span class="rc-pop-kbd">Alt+J</span>
        </button>
        <button class="rc-pop-row" @click="toggleOpt('env')">
          <Icon :name="showEnv ? 'check' : 'minus'" :size="12" :class="showEnv ? 'rc-ok' : 'rc-dim'" />
          <span class="rc-pop-main">{{ t("rc.optEnv") }}</span>
          <span class="rc-pop-kbd">Alt+E</span>
        </button>
        <button class="rc-pop-row" @click="toggleOpt('vm')">
          <Icon :name="showVm ? 'check' : 'minus'" :size="12" :class="showVm ? 'rc-ok' : 'rc-dim'" />
          <span class="rc-pop-main">{{ t("rc.optVm") }}</span>
          <span class="rc-pop-kbd">Alt+V</span>
        </button>
        <button class="rc-pop-row" @click="toggleOpt('props')">
          <Icon :name="showProps ? 'check' : 'minus'" :size="12" :class="showProps ? 'rc-ok' : 'rc-dim'" />
          <span class="rc-pop-main">{{ t("rc.optProps") }}</span>
          <span class="rc-pop-kbd">Alt+R</span>
        </button>
        <template v-if="active.kind === 'maven'">
          <div class="rc-pop-sep" />
          <button class="rc-pop-row" @click="toggleOpt('skip')">
            <Icon :name="active.skip_tests ? 'check' : 'minus'" :size="12" :class="active.skip_tests ? 'rc-ok' : 'rc-dim'" />
            <span class="rc-pop-main">{{ t("rc.optSkipTests") }}</span>
            <span class="rc-pop-kbd">Alt+T</span>
          </button>
          <button class="rc-pop-row" @click="toggleOpt('ws')">
            <Icon
              :name="active.resolve_workspace_artifacts ? 'check' : 'minus'"
              :size="12"
              :class="active.resolve_workspace_artifacts ? 'rc-ok' : 'rc-dim'"
            />
            <span class="rc-pop-main">{{ t("rc.optResolveWs") }}</span>
            <span class="rc-pop-kbd">Alt+W</span>
          </button>
        </template>
      </div>
    </Teleport>
  </div>
</template>

<script setup lang="ts">
import { computed, onMounted, onUnmounted, reactive, ref, watch } from "vue";
import Icon from "../common/Icon.vue";
import { useRunConfigStore } from "../../stores/runConfigs";
import { useProjectStore } from "../../stores/project";
import { useUiStore } from "../../stores/ui";
import { useVaultStore } from "../../stores/vault";
import { api } from "../../ipc/tauri";
import type { RunConfig, RunMode, WorkspaceMavenModule } from "../../types";
import { t, tf } from "../../i18n";

function createBlankConfig(
  kind: "maven" | "command" = "maven",
  workingDir = "",
  mod?: WorkspaceMavenModule | null,
): RunConfig {
  const rel = mod ? mod.rel_path : workingDir;
  const goal = kind === "maven" ? mod?.suggested_goal || "tomcat7:run" : "";
  const modName = mod?.name || rel.split("/").filter(Boolean).pop() || "App";
  return {
    id: `rc-${Date.now().toString(36)}-${Math.random().toString(36).slice(2, 6)}`,
    name: kind === "maven" ? `${modName} [${goal}]` : `${modName} [run]`,
    kind,
    working_dir: rel,
    command: goal,
    profiles: "",
    maven_args: "",
    maven_settings: "",
    maven_repo_local: "",
    skip_tests: true,
    offline: false,
    inherit_jdk: true,
    jdk_path: "",
    vm_options: "",
    properties: {},
    resolve_workspace_artifacts: true,
    env: {},
    debug_port: 5005,
    jrebel_enabled: true,
    auto_rebel_xml: true,
    open_console: true,
    ready_pattern: "",
    background: true,
  };
}

const store = useRunConfigStore();
const project = useProjectStore();
const showModules = ref(false);
const search = ref("");
const ui = useUiStore();
const vault = useVaultStore();

const drafts = ref<RunConfig[]>([]);
const activeId = ref("");
const envText = ref("");
const propsText = ref("");
const mavenOpen = ref(false);
const javaOpen = ref(true);
const jrebelOpen = ref(true);
const importing = ref(false);
const discovering = ref(false);
const launchMode = ref<RunMode>("jrebel_debug");

// Java 选项显隐控制（对齐 IDEA 「修改 ∨」行为：有内容自动展开，也可通过菜单显式开关）
const optForced = reactive({ jre: true, env: false, vm: false, props: false });

const dirBoxRef = ref<HTMLElement>();
const modMenuOpen = ref(false);
const modMenuPos = ref({ left: "0px", top: "0px", width: "360px" });

const modifyBtnRef = ref<HTMLElement>();
const modifyMenuOpen = ref(false);
const modifyMenuPos = ref({ left: "0px", top: "0px" });

function normRel(p: string): string {
  const s = p.trim().replace(/\\/g, "/").replace(/^\.\//, "").replace(/^\/+|\/+$/g, "");
  return s === "." ? "" : s;
}

function cloneConfigs(list: RunConfig[]): RunConfig[] {
  return list.map((c) => ({
    ...c,
    maven_repo_local: c.maven_repo_local ?? "",
    properties: { ...(c.properties ?? {}) },
    resolve_workspace_artifacts: c.resolve_workspace_artifacts ?? true,
    env: { ...(c.env ?? {}) },
  }));
}

function initDrafts() {
  drafts.value = cloneConfigs(store.configs);
  activeId.value =
    store.selectedId && drafts.value.some((c) => c.id === store.selectedId)
      ? store.selectedId
      : drafts.value[0]?.id ?? "";
  syncTextsFromActive();
}

const active = computed(() => drafts.value.find((c) => c.id === activeId.value) ?? null);

const grouped = computed(() => {
  const maven = drafts.value.filter((c) => c.kind === "maven");
  const cmd = drafts.value.filter((c) => c.kind !== "maven");
  const out: { kind: "maven" | "command"; label: string; items: RunConfig[] }[] = [];
  if (maven.length) out.push({ kind: "maven", label: t("rc.kindMaven"), items: maven });
  if (cmd.length) out.push({ kind: "command", label: t("rc.kindCmd"), items: cmd });
  return out;
});

/** 当前工作目录对应的自动识别 Maven 模块 */
const matchedModule = computed<WorkspaceMavenModule | null>(() => {
  const a = active.value;
  if (!a) return null;
  const wd = normRel(a.working_dir);
  return store.modules.find((m) => normRel(m.rel_path) === wd) ?? null;
});

const showJre = computed(() => optForced.jre || !active.value?.inherit_jdk);
const showVm = computed(() => optForced.vm || !!active.value?.vm_options.trim());
const showProps = computed(
  () => optForced.props || Object.keys(active.value?.properties ?? {}).length > 0,
);
const showEnv = computed(
  () => optForced.env || Object.keys(active.value?.env ?? {}).length > 0,
);

function mapToLines(rec: Record<string, string> | undefined): string {
  return Object.entries(rec ?? {})
    .map(([k, v]) => `${k}=${v}`)
    .join("\n");
}
function linesToMap(text: string): Record<string, string> {
  const map: Record<string, string> = {};
  for (const line of text.split(/\r?\n/)) {
    const trimmed = line.trim();
    if (!trimmed) continue;
    const eq = trimmed.indexOf("=");
    if (eq > 0) {
      map[trimmed.slice(0, eq).trim()] = trimmed.slice(eq + 1);
    }
  }
  return map;
}

function syncTextsFromActive() {
  const a = active.value;
  envText.value = mapToLines(a?.env);
  propsText.value = mapToLines(a?.properties);
  optForced.jre = true;
  optForced.vm = !!a?.vm_options.trim();
  optForced.props = Object.keys(a?.properties ?? {}).length > 0;
  optForced.env = Object.keys(a?.env ?? {}).length > 0;
}
function syncEnvFromText() {
  if (active.value) active.value.env = linesToMap(envText.value);
}
function syncPropsFromText() {
  if (active.value) active.value.properties = linesToMap(propsText.value);
}

watch(activeId, () => {
  syncTextsFromActive();
  if (active.value?.kind === "command") {
    launchMode.value = "run";
    javaOpen.value = false;
    jrebelOpen.value = false;
  } else {
    javaOpen.value = true;
    jrebelOpen.value = true;
  }
});

function selectDraft(id: string) {
  activeId.value = id;
  showModules.value = false;
}

function moduleKindBadge(m: WorkspaceMavenModule): string {
  if (m.has_tomcat) return "WAR · tomcat7";
  if (m.is_spring_boot) return "Spring Boot";
  if (m.packaging === "war") return "WAR";
  if (m.packaging === "pom") return "POM";
  return "JAR";
}

function closePopovers() {
  modMenuOpen.value = false;
  modifyMenuOpen.value = false;
}

function toggleModMenu() {
  if (modMenuOpen.value) {
    modMenuOpen.value = false;
    return;
  }
  modifyMenuOpen.value = false;
  const rect = dirBoxRef.value?.getBoundingClientRect();
  if (rect) {
    const w = Math.max(320, Math.min(rect.width, 460));
    const left = Math.max(8, Math.min(rect.left, window.innerWidth - w - 8));
    modMenuPos.value = { left: `${left}px`, top: `${rect.bottom + 4}px`, width: `${w}px` };
  }
  modMenuOpen.value = true;
}

function openModMenuIfEmpty() {
  if (active.value?.kind === "maven" && !active.value.working_dir && store.modules.length > 0 && !modMenuOpen.value) {
    toggleModMenu();
  }
}

function applyModule(m: WorkspaceMavenModule | null) {
  modMenuOpen.value = false;
  const a = active.value;
  if (!a) return;
  const prevMod = matchedModule.value;
  const nextDir = m ? m.rel_path : "";
  a.working_dir = nextDir;
  if (m && a.kind === "maven") {
    const goal = m.suggested_goal || a.command || "tomcat7:run";
    if (!a.command.trim() || a.command === "tomcat7:run" || a.command === prevMod?.suggested_goal) {
      if (m.suggested_goal) a.command = m.suggested_goal;
    }
    // 名称为默认自动格式时同步更新，保持与 IDEA 一致（如 EpointWXPS [tomcat7:run]）
    if (!a.name.trim() || a.name.startsWith("App [") || (prevMod && a.name.startsWith(`${prevMod.name} [`))) {
      a.name = `${m.name} [${a.command || goal}]`;
    }
  }
}

async function browseWorkDir() {
  closePopovers();
  const a = active.value;
  if (!a) return;
  try {
    const { open: openDialog } = await import("@tauri-apps/plugin-dialog");
    const root = vault.root;
    const base =
      root && a.working_dir
        ? `${root.replace(/[\\/]+$/, "")}\\${a.working_dir.replace(/\//g, "\\")}`
        : root || undefined;
    const picked = await openDialog({
      directory: true,
      title: t("rc.pickFolder"),
      defaultPath: base,
    });
    if (typeof picked !== "string" || !picked) return;
    const normPicked = picked.replace(/\\/g, "/").replace(/\/+$/, "");
    const normRoot = (root || "").replace(/\\/g, "/").replace(/\/+$/, "");
    if (!normRoot) return;
    const lowPicked = normPicked.toLowerCase();
    const lowRoot = normRoot.toLowerCase();
    if (lowPicked === lowRoot) {
      applyModule(store.modules.find((m) => normRel(m.rel_path) === "") ?? null);
      return;
    }
    if (!lowPicked.startsWith(`${lowRoot}/`)) {
      ui.notify(t("rc.outsideWorkspace"), "error");
      return;
    }
    const rel = normPicked.slice(normRoot.length + 1);
    const hit = store.modules.find((m) => normRel(m.rel_path).toLowerCase() === rel.toLowerCase());
    if (hit) {
      applyModule(hit);
    } else {
      a.working_dir = rel;
    }
  } catch (e) {
    ui.notify(String(e), "error");
  }
}

function hasProfile(id: string): boolean {
  const list = (active.value?.profiles ?? "")
    .split(/[\s,]+/)
    .map((s) => s.trim())
    .filter(Boolean);
  return list.includes(id);
}

function toggleProfile(id: string) {
  const a = active.value;
  if (!a) return;
  const list = a.profiles
    .split(/[\s,]+/)
    .map((s) => s.trim())
    .filter(Boolean);
  const idx = list.indexOf(id);
  if (idx >= 0) list.splice(idx, 1);
  else list.push(id);
  a.profiles = list.join(" ");
}

function toggleModifyMenu() {
  if (modifyMenuOpen.value) {
    modifyMenuOpen.value = false;
    return;
  }
  modMenuOpen.value = false;
  const rect = modifyBtnRef.value?.getBoundingClientRect();
  if (rect) {
    const w = 230;
    const left = Math.max(8, Math.min(rect.right - w, window.innerWidth - w - 8));
    const top = Math.min(rect.bottom + 4, window.innerHeight - 230);
    modifyMenuPos.value = { left: `${left}px`, top: `${top}px` };
  }
  modifyMenuOpen.value = true;
}

function toggleOpt(opt: "jre" | "env" | "vm" | "props" | "skip" | "ws") {
  const a = active.value;
  if (!a) return;
  javaOpen.value = true;
  if (opt === "jre") {
    optForced.jre = !showJre.value;
    if (!optForced.jre) a.inherit_jdk = true;
  } else if (opt === "env") {
    if (showEnv.value) {
      optForced.env = false;
      a.env = {};
      envText.value = "";
    } else {
      optForced.env = true;
    }
  } else if (opt === "vm") {
    if (showVm.value) {
      optForced.vm = false;
      a.vm_options = "";
    } else {
      optForced.vm = true;
    }
  } else if (opt === "props") {
    if (showProps.value) {
      optForced.props = false;
      a.properties = {};
      propsText.value = "";
    } else {
      optForced.props = true;
    }
  } else if (opt === "skip") {
    a.skip_tests = !a.skip_tests;
  } else if (opt === "ws") {
    a.resolve_workspace_artifacts = !a.resolve_workspace_artifacts;
  }
  modifyMenuOpen.value = false;
}

function addConfig(kind: "maven" | "command") {
  syncEnvFromText();
  syncPropsFromText();
  const defMod = store.modules.find((m) => m.suggested_goal) ?? store.modules[0] ?? null;
  const cfg = createBlankConfig(kind, defMod?.rel_path ?? "", kind === "maven" ? defMod : null);
  drafts.value.push(cfg);
  selectDraft(cfg.id);
}

function duplicateActive() {
  if (!active.value) return;
  syncEnvFromText();
  syncPropsFromText();
  const copy: RunConfig = {
    ...active.value,
    properties: { ...active.value.properties },
    env: { ...active.value.env },
    id: `rc-${Date.now().toString(36)}-${Math.random().toString(36).slice(2, 6)}`,
    name: `${active.value.name} (2)`,
  };
  drafts.value.push(copy);
  selectDraft(copy.id);
}

function removeActive() {
  if (!active.value) return;
  const idx = drafts.value.findIndex((c) => c.id === activeId.value);
  drafts.value = drafts.value.filter((c) => c.id !== activeId.value);
  activeId.value = drafts.value[Math.min(idx, drafts.value.length - 1)]?.id ?? "";
}

interface ModuleTask {
  action: string;
  command: string;
}

interface CatalogItem {
  path: string;
  name: string;
  kind: string;
  framework: string;
  role: string;
  port: number;
  tasks: ModuleTask[];
  dependencies: string[];
}

const scanning = computed(() => !project.loaded || store.modulesScanning);
const catalog = computed(() => {
  const model = project.model;
  const items: CatalogItem[] = [];
  const maven = new Map(store.modules.map(mod => [normRel(mod.rel_path), mod]));
  for (const mod of model?.modules ?? []) {
    const isMaven = mod.kind.startsWith("maven");
    const pom = isMaven ? maven.get(mod.path) : undefined;
    if (isMaven) maven.delete(mod.path);
    const tasks: ModuleTask[] = [];
    for (const task of model?.tasks ?? []) {
      if (task.module !== mod.path || task.kind !== mod.kind) continue;
      let command = task.suggest;
      if (isMaven) {
        command = command.replace(/^mvn /, "").replace(/ -DskipTests$/, "");
        if (task.action === "run" && pom) command = pom.suggested_goal;
      }
      if (command) tasks.push({ action: task.action, command });
    }
    if (!tasks.length) continue;
    items.push({
      ...mod,
      name: mod.kind === "node" && mod.entry ? mod.entry : mod.name,
      framework: mod.framework || (pom ? moduleKindBadge(pom) : mod.kind),
      role: pom?.suggested_goal ? "service" : mod.role,
      dependencies: pom?.workspace_deps ?? mod.local_packages ?? [],
      tasks,
    });
  }
  // Maven 专用扫描器还支持更深的嵌套工程。
  for (const [path, pom] of maven) {
    if (pom.suggested_goal) {
      items.push({ path, name: pom.name, kind: "maven", framework: moduleKindBadge(pom),
        role: "service", port: 0, dependencies: pom.workspace_deps, tasks: [{ action: "run", command: pom.suggested_goal }] });
    }
  }
  return items;
});

const filtered = computed(() => {
  const query = search.value.trim().toLowerCase();
  return catalog.value.filter(item =>
    [item.path, item.name, item.framework, item.kind, t("rc.role." + item.role)]
      .some(value => value.toLowerCase().includes(query)));
});

const conflicts = computed(() => {
  const seen = new Set<number>();
  const repeated = new Set<number>();
  for (const { port } of catalog.value) {
    if (port && seen.has(port)) repeated.add(port);
    seen.add(port);
  }
  return repeated;
});

function findDraft(item: CatalogItem, task: ModuleTask) {
  const kind = item.kind.startsWith("maven") ? "maven" : "command";
  return drafts.value.find(cfg => cfg.kind === kind && normRel(cfg.working_dir) === item.path
    && cfg.command.trim() === task.command);
}

function createTaskConfig(item: CatalogItem, task: ModuleTask) {
  const isMaven = item.kind.startsWith("maven");
  const config = createBlankConfig(isMaven ? "maven" : "command", item.path);
  const duplicate = catalog.value.some(other => other !== item && other.name === item.name);
  const name = duplicate ? (item.path || item.name) : item.name;
  config.name = name + " [" + t("rc.task." + task.action) + "]";
  config.command = task.command;
  config.background = ["run", "preview", "storybook"].includes(task.action);
  if (config.background && item.kind === "python") {
    config.ready_pattern = "Application startup complete|Running on http|Starting development server";
  }
  if (config.background && item.kind === "node") {
    config.ready_pattern = "Local:|ready in|Ready in|compiled successfully|Listening on";
  }
  config.skip_tests = isMaven && task.action !== "test";
  config.jrebel_enabled = isMaven;
  config.auto_rebel_xml = isMaven;
  return config;
}

function addTask(item: CatalogItem, task: ModuleTask) {
  const existing = findDraft(item, task);
  const config = existing ?? createTaskConfig(item, task);
  if (!existing) drafts.value.push(config);
  selectDraft(config.id);
}

async function rescan() {
  await Promise.all([store.scanModules(), project.refresh()]);
}

async function autoDiscover() {
  if (discovering.value) return;
  discovering.value = true;
  const workspace = vault.root;
  try {
    await rescan();
    if (workspace !== vault.root) return;
    const created: RunConfig[] = [];
    for (const item of catalog.value) {
      const task = item.tasks.find(candidate => candidate.action === "run");
      if (!task || findDraft(item, task)) continue;
      const cfg = createTaskConfig(item, task);
      drafts.value.push(cfg);
      created.push(cfg);
    }
    if (!created.length) {
      showModules.value = true;
      ui.notify(t("rc.autoDiscoverNone"), "info");
      return;
    }
    selectDraft(created[0].id);
    ui.notify(tf("rc.autoDiscoverDone", { n: created.length }), "success");
  } finally {
    discovering.value = false;
  }
}

async function importFromIdea() {
  importing.value = true;
  try {
    const found = await api.runConfigsImportIdea();
    const keys = new Set(drafts.value.map((c) => `${c.name}|${c.working_dir}|${c.command}`));
    const fresh = found.filter((c) => !keys.has(`${c.name}|${c.working_dir}|${c.command}`));
    if (!fresh.length) {
      ui.notify(t("rc.importNone"), "info");
      return;
    }
    drafts.value.push(...cloneConfigs(fresh));
    selectDraft(fresh[0].id);
    ui.notify(tf("rc.importDone", { n: fresh.length }), "success");
  } catch (e) {
    ui.notify(String(e), "error");
  } finally {
    importing.value = false;
  }
}

async function generateRebelXml() {
  if (!active.value) return;
  try {
    const rel = await api.runConfigEnsureRebelXml(
      active.value.working_dir || null,
      true,
      active.value.resolve_workspace_artifacts,
    );
    ui.notify(tf("rc.rebelXmlOk", { p: rel }), "success");
  } catch (e) {
    ui.notify(String(e), "error");
  }
}

function launchLabel(m: RunMode): string {
  if (m === "jrebel_debug") return t("rc.jrebelDebug");
  if (m === "jrebel") return t("rc.jrebelRun");
  if (m === "debug") return t("rc.debug");
  return t("rc.run");
}

function launchIcon(m: RunMode): string {
  if (m === "jrebel" || m === "jrebel_debug") return "rocket";
  if (m === "debug") return "bug";
  return "play";
}

async function persistDrafts(): Promise<boolean> {
  syncEnvFromText();
  syncPropsFromText();
  try {
    await store.saveAll(drafts.value, activeId.value);
    return true;
  } catch (e) {
    ui.notify(String(e), "error");
    return false;
  }
}

async function onApply() {
  if (await persistDrafts()) {
    ui.notify(t("rc.saved"), "success");
  }
}

async function onOk() {
  if (await persistDrafts()) {
    store.dialogOpen = false;
  }
}

async function saveAndLaunch(mode: RunMode) {
  if (!active.value) return;
  const targetId = active.value.id;
  if (!(await persistDrafts())) return;
  store.dialogOpen = false;
  await store.execute(targetId, mode);
}

function close() {
  closePopovers();
  store.dialogOpen = false;
}

function onKey(e: KeyboardEvent) {
  if (e.key === "Escape") {
    e.stopPropagation();
    if (modMenuOpen.value || modifyMenuOpen.value) {
      closePopovers();
      return;
    }
    close();
    return;
  }
  // IDEA 同款 Java 选项快捷键（Alt+J/E/V/R/T/W）
  if (e.altKey && !e.ctrlKey && !e.metaKey && active.value) {
    const k = e.key.toLowerCase();
    const map: Record<string, "jre" | "env" | "vm" | "props" | "skip" | "ws"> = {
      j: "jre",
      e: "env",
      v: "vm",
      r: "props",
      t: "skip",
      w: "ws",
    };
    const hit = map[k];
    if (hit && (active.value.kind === "maven" || (hit !== "skip" && hit !== "ws"))) {
      e.preventDefault();
      toggleOpt(hit);
    }
  }
}

onMounted(() => {
  initDrafts();
  if (active.value?.kind === "command" || !store.jrebel?.found) launchMode.value = "run";
  showModules.value = !active.value && !!catalog.value.length;
  if (!project.loaded && !project.scanId) void project.refresh();
  window.addEventListener("keydown", onKey);
});

onUnmounted(() => {
  window.removeEventListener("keydown", onKey);
});
</script>

<style scoped>
.rc-modal {
  width: min(860px, 92vw);
  height: min(620px, 88vh);
  padding: 0;
  display: flex;
  flex-direction: column;
  overflow: hidden;
}
.rc-head {
  height: 38px;
  display: flex;
  align-items: center;
  gap: 8px;
  padding: 0 12px 0 14px;
  border-bottom: 1px solid var(--background-modifier-border);
  flex-shrink: 0;
}
.rc-head-icon {
  color: var(--text-accent);
}
.rc-head-title {
  font-weight: 600;
  font-size: var(--font-ui-medium);
  color: var(--text-normal);
  flex: 1;
}
.rc-dependencies { display: flex; align-items: center; flex-wrap: wrap; gap: 4px; margin: 0 0 8px 22px; }
.rc-catalog-tools, .rc-module-title, .rc-task {
  display: flex;
  align-items: center;
  gap: 8px;
}
.rc-catalog-tools { position: sticky; top: 0; background: var(--background-primary); z-index: 1; }
.rc-catalog-tools input { flex: 1; min-width: 0; }
.rc-module { padding: 10px 0; border-bottom: 1px solid var(--background-modifier-border); }
.rc-module-title { flex-wrap: wrap; overflow-wrap: anywhere; margin-bottom: 4px; }
.rc-module-title span, .rc-module code { font-size: var(--font-ui-smaller); color: var(--text-muted); }
.rc-module-title .rc-conflict { color: var(--text-warning); }
.rc-module code { font-family: var(--font-mono); overflow-wrap: anywhere; }
.rc-module > code { display: block; margin: 0 0 6px 22px; }
.rc-task { width: 100%; padding: 5px 8px; border-radius: var(--radius-s); text-align: left; }
.rc-task span { min-width: 72px; flex-shrink: 0; }
.rc-task svg { flex: none; margin-left: auto; color: var(--text-muted); }
.rc-task:hover, .rc-modules-btn[aria-pressed="true"] { background: var(--background-modifier-hover); }
.rc-task, .rc-modules-btn, .rc-catalog-tools button { transition: transform var(--anim-press); }
@media (hover: hover) {
  .rc-dependencies button:active, .rc-task:active, .rc-modules-btn:active, .rc-catalog-tools button:active { transform: scale(0.96); }
}
.rc-close {
  width: 24px;
  height: 24px;
  display: flex;
  align-items: center;
  justify-content: center;
  border-radius: var(--radius-s);
  color: var(--text-muted);
  transition: background var(--anim-hover), color var(--anim-hover), transform var(--anim-press);
}
.rc-close:hover {
  background: var(--background-modifier-hover);
  color: var(--text-normal);
}
.rc-close:active {
  transform: scale(0.92);
}
@media (hover: none) {
  .rc-close:active {
    transform: none;
  }
}
.rc-body {
  flex: 1;
  min-height: 0;
  display: flex;
  overflow: hidden;
}
.rc-side {
  width: 256px;
  flex-shrink: 0;
  border-right: 1px solid var(--background-modifier-border);
  background: var(--background-primary-alt);
  display: flex;
  flex-direction: column;
  overflow: hidden;
}
.rc-side-bar {
  display: flex;
  align-items: center;
  gap: 2px;
  padding: 6px 8px;
  border-bottom: 1px solid var(--background-modifier-border);
  flex-shrink: 0;
}
.rc-side-spacer {
  flex: 1;
}
.rc-icon-btn {
  width: 24px;
  height: 24px;
  display: flex;
  align-items: center;
  justify-content: center;
  border-radius: var(--radius-s);
  color: var(--text-muted);
  transition: background var(--anim-hover), color var(--anim-hover), transform var(--anim-press);
}
.rc-icon-btn:hover:not(:disabled) {
  background: var(--background-modifier-hover);
  color: var(--text-normal);
}
.rc-icon-btn:active:not(:disabled) {
  transform: scale(0.92);
}
@media (hover: none) {
  .rc-icon-btn:active:not(:disabled) {
    transform: none;
  }
}
.rc-icon-btn:disabled {
  opacity: 0.35;
  pointer-events: none;
}
.rc-mini-btn {
  height: 23px;
  padding: 0 6px;
  display: inline-flex;
  align-items: center;
  gap: 3px;
  border-radius: var(--radius-s);
  font-size: var(--font-ui-smaller);
  color: var(--text-accent);
  background: var(--interactive-accent-hover-alt);
  white-space: nowrap;
  transition: opacity var(--anim-hover), transform var(--anim-press);
}
.rc-mini-btn:hover:not(:disabled) {
  opacity: 0.9;
}
.rc-mini-btn:active:not(:disabled) {
  transform: scale(0.96);
}
@media (hover: none) {
  .rc-mini-btn:active:not(:disabled) {
    transform: none;
  }
}
.rc-list {
  flex: 1;
  overflow-y: auto;
  padding: 6px;
  display: flex;
  flex-direction: column;
  gap: 2px;
}
.rc-group-title {
  display: flex;
  align-items: center;
  gap: 6px;
  padding: 5px 6px 3px;
  font-size: var(--font-ui-smaller);
  font-weight: 600;
  color: var(--text-muted);
}
.rc-item {
  width: 100%;
  display: flex;
  align-items: center;
  gap: 6px;
  padding: 5px 8px 5px 18px;
  border-radius: var(--radius-s);
  text-align: left;
  color: var(--text-normal);
  font-size: var(--font-ui-size);
  transition: background var(--anim-hover);
}
.rc-item:hover {
  background: var(--background-modifier-hover);
}
.rc-item.is-active {
  background: var(--interactive-accent-hover-alt);
  color: var(--text-accent);
  font-weight: 600;
}
.rc-item-icon {
  flex-shrink: 0;
  color: var(--text-faint);
}
.rc-item.is-active .rc-item-icon {
  color: var(--text-accent);
}
.rc-item-name {
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}
.rc-list-empty {
  padding: 20px 10px;
  text-align: center;
  color: var(--text-faint);
  font-size: var(--font-ui-smaller);
  line-height: 1.5;
}
.rc-form {
  flex: 1;
  min-width: 0;
  overflow-y: auto;
  padding: 14px 18px;
  display: flex;
  flex-direction: column;
  gap: 10px;
}
.rc-form-empty {
  align-items: center;
  justify-content: center;
  color: var(--text-muted);
  gap: 12px;
}
.rc-empty-icon {
  color: var(--text-faint);
}
.rc-empty-btns {
  display: flex;
  flex-wrap: wrap;
  justify-content: center;
  gap: 8px;
}
.rc-row {
  display: flex;
  align-items: center;
  gap: 10px;
}
.rc-row-top {
  align-items: flex-start;
}
.rc-label {
  width: 112px;
  flex-shrink: 0;
  color: var(--text-muted);
  font-size: var(--font-ui-size);
}
.rc-label-top {
  padding-top: 5px;
}
.rc-col {
  flex: 1;
  min-width: 0;
  display: flex;
  flex-direction: column;
  gap: 4px;
}
.rc-input,
.rc-select {
  flex: 1;
  min-width: 0;
  height: 28px;
}
/* IDEA 风格工作目录组合框：输入框 + 自动识别下拉 + 内联文件夹图标 */
.rc-dir-wrap {
  display: flex;
  align-items: center;
  height: 28px;
  background: var(--background-primary);
  border: 1px solid var(--background-modifier-border);
  border-radius: var(--radius-s);
  overflow: hidden;
  transition: border-color var(--anim-hover);
}
.rc-dir-wrap:focus-within {
  border-color: var(--interactive-accent);
}
.rc-dir-input {
  flex: 1;
  min-width: 0;
  height: 100%;
  border: 0;
  background: transparent;
  padding: 0 8px;
  color: var(--text-normal);
  outline: none;
}
.rc-dir-btn {
  width: 26px;
  height: 100%;
  display: flex;
  align-items: center;
  justify-content: center;
  color: var(--text-muted);
  flex-shrink: 0;
  transition: background var(--anim-hover), color var(--anim-hover), transform var(--anim-press);
}
.rc-dir-btn:hover {
  background: var(--background-modifier-hover);
  color: var(--text-normal);
}
.rc-dir-btn:active {
  transform: scale(0.92);
}
@media (hover: none) {
  .rc-dir-btn:active {
    transform: none;
  }
}
.rc-mod-meta {
  display: flex;
  align-items: center;
  flex-wrap: wrap;
  gap: 6px;
  font-size: var(--font-ui-smaller);
}
.rc-mod-coord {
  color: var(--text-faint);
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}
.rc-tag {
  padding: 1px 6px;
  border-radius: var(--radius-s);
  background: var(--background-modifier-hover);
  color: var(--text-muted);
  font-size: 10px;
  font-weight: 600;
  flex-shrink: 0;
}
.rc-tag.is-accent {
  background: var(--interactive-accent-hover-alt);
  color: var(--text-accent);
}
.rc-tag.is-ok {
  color: var(--text-success);
}
.rc-prof-chips {
  display: flex;
  align-items: center;
  flex-wrap: wrap;
  gap: 4px;
}
.rc-prof-chip {
  height: 20px;
  padding: 0 7px;
  border-radius: var(--radius-s);
  border: 1px solid var(--background-modifier-border);
  background: var(--background-primary);
  color: var(--text-muted);
  font-size: var(--font-ui-smaller);
  font-family: var(--font-mono);
  transition: background var(--anim-hover), color var(--anim-hover), border-color var(--anim-hover), transform var(--anim-press);
}
.rc-prof-chip:hover {
  color: var(--text-normal);
  background: var(--background-modifier-hover);
}
.rc-prof-chip.is-on {
  border-color: var(--interactive-accent);
  background: var(--interactive-accent-hover-alt);
  color: var(--text-accent);
}
.rc-prof-chip:active {
  transform: scale(0.95);
}
@media (hover: none) {
  .rc-prof-chip:active {
    transform: none;
  }
}
.rc-port {
  max-width: 110px;
  background: var(--background-primary);
  border: 1px solid var(--background-modifier-border);
  border-radius: var(--radius-s);
  padding: 0 8px;
  color: var(--text-normal);
}
.rc-textarea {
  flex: 1;
  min-width: 0;
  padding: 6px 8px;
  background: var(--background-primary);
  border: 1px solid var(--background-modifier-border);
  border-radius: var(--radius-s);
  color: var(--text-normal);
  resize: vertical;
  font-size: var(--font-ui-smaller);
}
.rc-mono {
  font-family: var(--font-mono);
  font-size: var(--font-ui-smaller);
}
.rc-hint {
  font-size: var(--font-ui-smaller);
  color: var(--text-faint);
}
.rc-seg {
  display: inline-flex;
  gap: 2px;
  padding: 2px;
  background: var(--background-primary);
  border: 1px solid var(--background-modifier-border);
  border-radius: var(--radius-s);
}
.rc-seg-btn {
  height: 24px;
  padding: 0 12px;
  border-radius: var(--radius-s);
  color: var(--text-muted);
  font-size: var(--font-ui-smaller);
}
.rc-seg-btn.is-on {
  background: var(--interactive-accent-hover-alt);
  color: var(--text-accent);
  font-weight: 600;
}
.rc-sec-title {
  margin-top: 4px;
  font-size: var(--font-ui-smaller);
  font-weight: 600;
  color: var(--text-muted);
  border-bottom: 1px solid var(--background-modifier-border);
  padding-bottom: 4px;
}
.rc-checks {
  display: flex;
  flex-wrap: wrap;
  gap: 14px;
  padding-left: 122px;
}
.rc-fold-body .rc-checks {
  padding-left: 0;
}
.rc-check {
  display: inline-flex;
  align-items: center;
  gap: 6px;
  color: var(--text-normal);
  font-size: var(--font-ui-smaller);
  cursor: pointer;
}
.rc-fold,
.rc-fold-head {
  display: flex;
  align-items: center;
  gap: 6px;
  padding: 6px 0 4px;
  border-top: 1px solid var(--background-modifier-border);
  color: var(--text-normal);
  font-weight: 600;
  font-size: var(--font-ui-size);
  text-align: left;
}
.rc-fold-toggle {
  display: inline-flex;
  align-items: center;
  gap: 6px;
  color: var(--text-normal);
  font-weight: 600;
  font-size: var(--font-ui-size);
}
.rc-modify-btn {
  margin-left: auto;
  height: 22px;
  padding: 0 7px;
  display: inline-flex;
  align-items: center;
  gap: 3px;
  border-radius: var(--radius-s);
  color: var(--text-accent);
  font-size: var(--font-ui-smaller);
  font-weight: 500;
  transition: background var(--anim-hover), transform var(--anim-press);
}
.rc-modify-btn:hover {
  background: var(--interactive-accent-hover-alt);
}
.rc-modify-btn:active {
  transform: scale(0.95);
}
@media (hover: none) {
  .rc-modify-btn:active {
    transform: none;
  }
}
.rc-fold-body {
  display: flex;
  flex-direction: column;
  gap: 8px;
  padding-left: 14px;
}
/* IDEA 同款可移除胶囊标签（如 解析工作区工件(W) ×） */
.rc-pills {
  display: flex;
  flex-wrap: wrap;
  gap: 6px;
}
.rc-pill {
  height: 24px;
  padding: 0 6px 0 10px;
  display: inline-flex;
  align-items: center;
  gap: 5px;
  border-radius: 999px;
  background: var(--background-modifier-hover);
  border: 1px solid var(--background-modifier-border);
  color: var(--text-normal);
  font-size: var(--font-ui-smaller);
}
.rc-pill-x {
  width: 16px;
  height: 16px;
  display: flex;
  align-items: center;
  justify-content: center;
  border-radius: 50%;
  color: var(--text-muted);
  transition: background var(--anim-hover), color var(--anim-hover);
}
.rc-pill-x:hover {
  background: var(--background-primary);
  color: var(--text-normal);
}
.rc-ws-deps {
  display: flex;
  align-items: flex-start;
  gap: 6px;
  padding: 5px 8px;
  border-radius: var(--radius-s);
  background: var(--background-primary);
  border: 1px solid var(--background-modifier-border);
  font-size: var(--font-ui-smaller);
  color: var(--text-normal);
  line-height: 1.45;
}
.rc-ws-deps-ic {
  color: var(--text-accent);
  flex-shrink: 0;
  margin-top: 2px;
}
.rc-ws-deps-dim {
  color: var(--text-faint);
}
.rc-jr-pill {
  margin-left: auto;
  padding: 1px 7px;
  border-radius: var(--radius-s);
  font-size: 10px;
  font-weight: 600;
}
.rc-jr-pill.is-ok {
  color: var(--text-success);
  background: var(--background-modifier-hover);
}
.rc-jr-pill.is-miss {
  color: var(--text-warning);
  background: var(--background-modifier-hover);
}
.rc-jr-status {
  display: flex;
  align-items: center;
  gap: 8px;
  padding: 6px 8px;
  border-radius: var(--radius-s);
  background: var(--background-primary);
  border: 1px solid var(--background-modifier-border);
}
.rc-ok {
  color: var(--text-success);
  flex-shrink: 0;
}
.rc-warn {
  color: var(--text-warning);
  flex-shrink: 0;
}
.rc-dim {
  color: var(--text-faint);
  opacity: 0.45;
  flex-shrink: 0;
}
.rc-jr-path {
  flex: 1;
  min-width: 0;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
  font-family: var(--font-mono);
  font-size: var(--font-ui-smaller);
  color: var(--text-muted);
}
.rc-jr-actions {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 8px;
}
.rc-foot {
  display: flex;
  align-items: center;
  gap: 8px;
  padding: 10px 14px;
  border-top: 1px solid var(--background-modifier-border);
  background: var(--background-secondary);
  flex-shrink: 0;
}
.rc-foot-spacer {
  flex: 1;
}
.rc-launch-split {
  display: inline-flex;
  align-items: center;
  gap: 4px;
}
.rc-launch-btn {
  color: var(--text-success);
}
.rc-launch-select {
  height: var(--input-height);
  font-size: var(--font-ui-smaller);
}

/* ---- 弹出菜单（自动识别模块列表 & Java 选项修改菜单） ---- */
.rc-pop {
  position: fixed;
  z-index: 420;
  padding: 4px;
  border: 1px solid var(--background-modifier-border);
  border-radius: var(--radius-m);
  background: var(--background-secondary);
  box-shadow: var(--shadow-l2);
  animation: rc-pop-in var(--anim-enter);
}
@keyframes rc-pop-in {
  from {
    opacity: 0;
    transform: translateY(-4px);
  }
}
.rc-mod-pop {
  max-height: 280px;
  overflow-y: auto;
}
.rc-mod-opts {
  width: 230px;
}
.rc-pop-title {
  padding: 5px 8px 4px;
  font-size: var(--font-ui-smaller);
  font-weight: 600;
  color: var(--text-muted);
  border-bottom: 1px solid var(--background-modifier-border);
  margin-bottom: 3px;
}
.rc-pop-row {
  width: 100%;
  display: flex;
  align-items: center;
  gap: 8px;
  padding: 5px 8px;
  border-radius: var(--radius-s);
  color: var(--text-normal);
  font-size: var(--font-ui-size);
  text-align: left;
  transition: background var(--anim-hover), transform var(--anim-press);
}
.rc-pop-row:hover {
  background: var(--background-modifier-hover);
}
.rc-pop-row:active {
  transform: scale(0.98);
}
@media (hover: none) {
  .rc-pop-row:active {
    transform: none;
  }
}
.rc-pop-row.is-sel {
  background: var(--interactive-accent-hover-alt);
}
.rc-pop-ic {
  color: var(--text-accent);
  flex-shrink: 0;
}
.rc-pop-col {
  flex: 1;
  min-width: 0;
  display: flex;
  flex-direction: column;
  gap: 1px;
}
.rc-pop-line {
  display: flex;
  align-items: center;
  gap: 6px;
}
.rc-pop-main {
  flex: 1;
  min-width: 0;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}
.rc-pop-sub {
  font-size: var(--font-ui-smaller);
  color: var(--text-faint);
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}
.rc-pop-kbd {
  margin-left: auto;
  font-size: 10px;
  font-family: var(--font-mono);
  color: var(--text-faint);
}
.rc-pop-sep {
  height: 1px;
  margin: 4px 6px;
  background: var(--background-modifier-border);
}
</style>
