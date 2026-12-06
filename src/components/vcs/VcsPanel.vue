<template>
  <div class="gp-panel">
    <!-- 顶部栏：VCS 类型 + 分支/版本 + 刷新/层级操作 -->
    <div class="emd-panel-header gp-head">
      <Icon name="git-branch" :size="13" />
      <span class="gp-kind">{{ kindLabel }}</span>
      <span class="gp-branch" :title="remoteUrl ? `${headLabel}\n${remoteUrl}` : headLabel">{{ headLabel }}</span>
      <span class="gp-count">{{ files.length }}</span>
      <button
        v-if="files.length > 0"
        class="gp-tool-btn"
        title="将全部非删除变更文件加入打包批次"
        @click="addAllToBatch"
      >
        <Icon name="archive" :size="12" />
      </button>
      <button class="gp-tool-btn" :title="t('gt.refresh')" :disabled="loading || busy" @click="refresh(true)">
        <Icon name="refresh-cw" :size="12" />
      </button>
      <button
        v-if="tab === 'changes'"
        class="gp-tool-btn"
        :class="{ 'is-on': compactDirs && !flatMode }"
        title="展开最小层级（合并单链空目录并直达变更文件）"
        @click="expandMinimal"
      >
        <Icon name="layers" :size="12" />
      </button>
      <button
        v-if="tab === 'changes'"
        class="gp-tool-btn"
        :class="{ 'is-on': flatMode }"
        :title="flatMode ? '切回树形目录视图' : '切换平铺文件视图'"
        @click="flatMode = !flatMode"
      >
        <Icon name="list" :size="12" />
      </button>
      <button
        v-if="tab === 'changes' && !flatMode"
        class="gp-tool-btn"
        :title="allExpanded ? t('gt.collapseAll') : t('gt.expandAll')"
        @click="toggleAll"
      >
        <Icon :name="allExpanded ? 'minimize-2' : 'maximize-2'" :size="12" />
      </button>
    </div>

    <!-- Git / SVN 切换 + 变更/历史 视图切签 -->
    <div class="gp-top-tabs">
      <div class="gp-kind-seg">
        <button class="gp-kind-btn" :class="{ 'is-active': currentKind === 'git' }" @click="switchTo('git')">Git</button>
        <button class="gp-kind-btn" :class="{ 'is-active': currentKind === 'svn' }" @click="switchTo('svn')">SVN</button>
      </div>
      <div class="gp-view-seg">
        <button class="gp-view-btn" :class="{ 'is-active': tab === 'changes' }" @click="tab = 'changes'">
          变更 ({{ files.length }})
        </button>
        <button class="gp-view-btn" :class="{ 'is-active': tab === 'log' }" @click="openLogTab">
          提交历史
        </button>
      </div>
    </div>

    <!-- 完整 Git / SVN 操作工具栏 -->
    <div v-if="isRepo" class="gp-cmd-bar">
      <template v-if="currentKind === 'svn'">
        <button class="gp-cmd-btn" :disabled="busy" title="从服务器更新最新代码 (svn update)" @click="execVcs('update', [])">
          <Icon name="download" :size="12" /> 更新
        </button>
        <button
          class="gp-cmd-btn is-accent"
          :disabled="busy || files.length === 0"
          title="提交并推送已选或全部改动到 SVN 服务器 (svn commit)"
          @click="quickPushAction"
        >
          <Icon name="rocket" :size="12" /> 提交推送
        </button>
        <button
          class="gp-cmd-btn"
          :disabled="busy || selectedPaths.size === 0"
          title="将勾选的未跟踪文件纳入 SVN (svn add)"
          @click="execVcs('add', [...selectedPaths])"
        >
          <Icon name="plus" :size="12" /> 加入
        </button>
        <button
          class="gp-cmd-btn is-danger"
          :disabled="busy || selectedPaths.size === 0"
          title="回滚勾选文件的本地改动 (svn revert)"
          @click="revertPaths([...selectedPaths])"
        >
          <Icon name="refresh-cw" :size="12" /> 回滚
        </button>
        <button class="gp-cmd-btn" :disabled="busy" title="清理工作副本锁定 (svn cleanup)" @click="execVcs('cleanup', [])">
          <Icon name="wrench" :size="12" /> 清理
        </button>
        <button
          class="gp-cmd-btn"
          :class="{ 'is-on': svnPanelOpen }"
          :disabled="busy"
          title="查看 SVN 地址、切换分支 (switch)、更新到指定版本或合并 (merge)"
          @click="svnPanelOpen = !svnPanelOpen"
        >
          <Icon name="git-branch" :size="12" /> 分支/切版
        </button>
      </template>
      <template v-else>
        <button class="gp-cmd-btn" :disabled="busy" title="拉取远端更新 (git pull)" @click="execVcs('pull', [])">
          <Icon name="download" :size="12" /> 拉取
          <span v-if="behind > 0" class="gp-sync-badge">↓{{ behind }}</span>
        </button>
        <button
          class="gp-cmd-btn"
          :class="{ 'is-accent': ahead > 0 }"
          :disabled="busy"
          title="推送本地提交到远端 (git push；新分支自动绑定 origin 上游)"
          @click="execVcs('push', [])"
        >
          <Icon name="rocket" :size="12" /> 推送
          <span v-if="ahead > 0" class="gp-sync-badge">↑{{ ahead }}</span>
        </button>
        <button class="gp-cmd-btn" :disabled="busy" title="抓取远端分支与标签 (git fetch --all --prune)" @click="execVcs('fetch', [])">
          <Icon name="cloud" :size="12" /> 抓取
        </button>
        <button
          class="gp-cmd-btn is-danger"
          :disabled="busy || selectedPaths.size === 0"
          title="回滚勾选文件的本地修改 (git checkout HEAD)"
          @click="revertPaths([...selectedPaths])"
        >
          <Icon name="refresh-cw" :size="12" /> 回滚
        </button>
        <button class="gp-cmd-btn" :disabled="busy" title="暂存当前改动 (git stash push -u)" @click="execVcs('stash', [])">
          <Icon name="archive" :size="12" /> 储藏
        </button>
        <button class="gp-cmd-btn" :disabled="busy" title="恢复最近一次储藏 (git stash pop)" @click="execVcs('stash_pop', [])">
          <Icon name="external-link" :size="12" /> 恢复
        </button>
        <button
          class="gp-cmd-btn"
          :class="{ 'is-on': branchBarOpen }"
          :disabled="busy"
          title="分支管理：切换 / 新建 / 合并 / 删除 / Rebase 拉取"
          @click="toggleBranchBar"
        >
          <Icon name="git-branch" :size="12" /> 分支
        </button>
      </template>
    </div>

    <!-- Git 分支管理抽屉（切换 / 合并 / 删除 / 新建 / Rebase 拉取） -->
    <div v-if="isRepo && currentKind === 'git' && branchBarOpen" class="gp-branch-bar">
      <div v-if="remoteUrl" class="gp-url-row" :title="remoteUrl" @click="copyText(remoteUrl, '已复制远端仓库地址')">
        <Icon name="link" :size="11" />
        <span class="gp-url-txt">{{ remoteUrl }}</span>
      </div>
      <div class="gp-branch-row">
        <select v-model="pickBranch" class="gp-branch-sel">
          <option v-for="b in branches" :key="b" :value="b">{{ b }}</option>
        </select>
        <button
          class="gp-mini-btn"
          :disabled="busy || !pickBranch || pickBranch === vault.vcsBranch"
          title="切换到所选分支"
          @click="checkoutSelectedBranch"
        >
          切换
        </button>
        <button
          class="gp-mini-btn"
          :disabled="busy || !pickBranch || pickBranch === vault.vcsBranch"
          title="将所选分支合并到当前分支 (git merge)"
          @click="mergeSelectedBranch"
        >
          合并
        </button>
        <button
          class="gp-mini-btn is-danger"
          :disabled="busy || !pickBranch || pickBranch === vault.vcsBranch"
          title="删除所选本地分支 (git branch -d)"
          @click="deleteSelectedBranch"
        >
          删除
        </button>
      </div>
      <div class="gp-branch-row">
        <input
          v-model="newBranchName"
          type="text"
          class="gp-branch-in"
          placeholder="新建分支名，如 feat/order-export"
          @keydown.enter="createNewBranch"
        />
        <button class="gp-mini-btn is-accent" :disabled="busy || !newBranchName.trim()" @click="createNewBranch">
          新建
        </button>
        <button class="gp-mini-btn" :disabled="busy" title="拉取并变基 (git pull --rebase)" @click="execVcs('pull_rebase', [])">
          Rebase
        </button>
      </div>
    </div>

    <!-- SVN 分支切换 / 切版本 / 合并抽屉 -->
    <div v-if="isRepo && currentKind === 'svn' && svnPanelOpen" class="gp-branch-bar">
      <div v-if="remoteUrl" class="gp-url-row" :title="remoteUrl" @click="copyText(remoteUrl, '已复制 SVN 仓库地址')">
        <Icon name="link" :size="11" />
        <span class="gp-url-txt">{{ remoteUrl }}</span>
      </div>
      <div class="gp-branch-row">
        <input
          v-model="svnTargetUrl"
          type="text"
          class="gp-branch-in"
          placeholder="SVN 分支 URL 或相对路径（如 ^/branches/xxx）"
        />
        <button class="gp-mini-btn" :disabled="busy || !svnTargetUrl.trim()" title="切换到目标分支 (svn switch)" @click="svnSwitch">
          切换
        </button>
        <button class="gp-mini-btn" :disabled="busy || !svnTargetUrl.trim()" title="合并目标分支 (svn merge)" @click="svnMerge">
          合并
        </button>
      </div>
      <div class="gp-branch-row">
        <input
          v-model="svnTargetRev"
          type="text"
          class="gp-branch-in"
          placeholder="更新到指定版本号（如 r32500 / HEAD）"
          @keydown.enter="svnUpdateRev"
        />
        <button class="gp-mini-btn is-accent" :disabled="busy || !svnTargetRev.trim()" @click="svnUpdateRev">
          切版本
        </button>
      </div>
    </div>

    <!-- 仓库根在工作区子目录提示 -->
    <div v-if="isRepo && repoRoot" class="gp-nested">
      <Icon name="folder" :size="11" />
      <span>{{ tf("gt.nestedRepo", { path: repoRoot }) }}</span>
    </div>

    <!-- 正在执行命令指示条（三点脉冲，禁用旋转 spinner） -->
    <div v-if="busy" class="gp-busy-bar">
      <span class="gp-dots"><i /><i /><i /></span>
      <span>{{ busyText }}</span>
    </div>

    <!-- 最近一次操作结果反馈条（常驻可见，支持一键查看变更文件明细或筛选冲突） -->
    <div v-else-if="lastReport" class="gp-res-bar" :class="'is-' + lastReport.kind">
      <Icon
        :name="lastReport.kind === 'error' ? 'x' : lastReport.kind === 'warning' ? 'alert-triangle' : 'check'"
        :size="12"
        class="gp-res-ic"
      />
      <span class="gp-res-txt" :title="lastReport.summary">{{ lastReport.summary }}</span>
      <span v-if="lastReport.durationMs != null" class="gp-res-dur">
        {{ lastReport.durationMs >= 1000 ? (lastReport.durationMs / 1000).toFixed(1) + 's' : lastReport.durationMs + 'ms' }}
      </span>
      <button
        v-if="lastConflicts > 0"
        class="gp-res-btn is-warn"
        title="仅查看冲突文件"
        @click="filterConflicts"
      >
        冲突
      </button>
      <button
        v-if="lastReport.output || (lastReport.files && lastReport.files.length)"
        class="gp-res-btn"
        title="查看本次涉及的文件清单与完整输出日志"
        @click="ui.openReport(lastReport)"
      >
        明细
      </button>
      <button class="gp-res-x" title="关闭提示" @click="lastReport = null">
        <Icon name="x" :size="11" />
      </button>
    </div>

    <!-- 视图 A：变更提交列表（对标 IDEA Commit Changelist） -->
    <template v-if="tab === 'changes'">
      <div v-if="isRepo && files.length > 0" class="gp-filter-bar">
        <Icon name="search" :size="11" class="gp-filter-ic" />
        <input
          v-model="fileQuery"
          type="text"
          class="gp-filter-in"
          placeholder="筛选变更文件或目录…"
          @keydown.esc="fileQuery = ''"
        />
        <button v-if="fileQuery" class="gp-filter-x" @click="fileQuery = ''">
          <Icon name="x" :size="10" />
        </button>
      </div>

      <div v-if="isRepo && files.length > 0" class="gp-sel-bar">
        <label class="gp-sel-all">
          <input
            type="checkbox"
            :checked="allChecked"
            :indeterminate="selectedPaths.size > 0 && !allChecked"
            @change="toggleSelectAll"
          />
          <span>已选 {{ selectedPaths.size }}/{{ filteredFiles.length }}</span>
        </label>
        <span class="gp-legend" title="点击按状态筛选：修改(M) / 新增(A) / 未跟踪(U) / 删除(D)">
          <button class="lg-btn lg-m" :class="{ 'is-on': statusFilter === 'M' }" @click="toggleStatusFilter('M')">M</button>
          <button class="lg-btn lg-a" :class="{ 'is-on': statusFilter === 'A' }" @click="toggleStatusFilter('A')">A</button>
          <button class="lg-btn lg-u" :class="{ 'is-on': statusFilter === '?' }" @click="toggleStatusFilter('?')">U</button>
          <button class="lg-btn lg-d" :class="{ 'is-on': statusFilter === 'D' }" @click="toggleStatusFilter('D')">D</button>
        </span>
        <button
          v-if="selectedPaths.size > 0"
          class="gp-batch-pill"
          title="将勾选文件加入打包批次"
          @click="addSelectedToBatch"
        >
          <Icon name="archive" :size="11" /> 打包
        </button>
      </div>

      <div class="gp-list">
        <div v-if="!isRepo" class="gp-empty">{{ t("gt.notRepo") }}</div>
        <div v-else-if="files.length === 0" class="gp-empty">{{ t("gt.clean") }}</div>
        <div v-else-if="flatNodes.length === 0" class="gp-empty">没有符合筛选条件的变更</div>
        <div
          v-for="n in flatNodes"
          :key="n.path"
          class="emd-tree-item gp-node"
          :class="{
            'is-dir': n.isDir,
            'is-active': !n.isDir && n.path === editor.activePath,
            'is-multi-selected': !n.isDir && selectedPaths.has(n.path),
            ['st-' + badgeClass(n.status)]: !n.isDir,
          }"
          :style="{ paddingLeft: 6 + n.depth * 13 + 'px' }"
          :title="n.isDir ? `${n.path}（${n.fileCount ?? 0} 项变更）` : `${n.path} [${statusLabel(n.status)}]`"
          @click="onNodeClick(n, $event)"
          @contextmenu.prevent="openNodeMenu($event, n)"
        >
          <input
            v-if="!n.isDir"
            type="checkbox"
            class="gp-file-cb"
            :checked="selectedPaths.has(n.path)"
            @click.stop
            @change="toggleFileCheck(n.path)"
          />
          <input
            v-else
            type="checkbox"
            class="gp-file-cb"
            :checked="isDirChecked(n.path)"
            :indeterminate="isDirPartial(n.path)"
            @click.stop
            @change="toggleDirCheck(n.path)"
          />
          <Icon
            v-if="n.isDir"
            :name="expanded.has(n.path) ? 'chevron-down' : 'chevron-right'"
            :size="12"
            class="gp-chevron"
          />
          <Icon
            v-if="n.isDir"
            name="folder"
            :size="13"
            class="gp-diricon"
          />
          <span class="gp-name">{{ n.name }}</span>
          <span v-if="n.isDir && n.fileCount" class="gp-dir-cnt">{{ n.fileCount }}</span>
          <span v-if="!n.isDir && flatMode && n.dirHint" class="gp-dir-hint">{{ n.dirHint }}</span>
          <span v-if="!n.isDir" class="gp-badge" :class="'s-' + badgeClass(n.status)">
            {{ n.status === "?" ? "U" : n.status || "M" }}
          </span>
          <span v-if="!n.isDir" class="gp-row-ops" @click.stop>
            <button
              v-if="n.status === '?'"
              class="gp-op-btn"
              title="加入版本控制 (Add)"
              @click="execVcs('add', [n.path])"
            >
              <Icon name="plus" :size="11" />
            </button>
            <button class="gp-op-btn" :title="t('gt.diff')" @click="showDiffByPath(n.path)">
              <Icon name="file-diff" :size="11" />
            </button>
            <button
              v-if="n.status !== '?'"
              class="gp-op-btn is-danger"
              title="还原撤销修改 (Revert)"
              @click="revertPaths([n.path])"
            >
              <Icon name="refresh-cw" :size="11" />
            </button>
          </span>
        </div>
      </div>

      <!-- 底部提交与推送区（常驻固定在面板底部） -->
      <div v-if="isRepo" class="gp-commit-box">
        <div class="gp-commit-meta">
          <span class="gp-commit-scope">{{ commitScopeLabel }}</span>
          <label v-if="currentKind === 'git'" class="gp-amend-chk" title="将本次改动追加到最近一次提交 (--amend)">
            <input v-model="amendCommit" type="checkbox" />
            <span>Amend</span>
          </label>
        </div>
        <textarea
          ref="commitInputRef"
          v-model="commitMsg"
          class="gp-commit-in"
          rows="2"
          :placeholder="currentKind === 'svn' ? '填写提交说明（Ctrl+Enter 直接提交并推送到 SVN）…' : '填写提交说明（Ctrl+Enter 提交，Ctrl+Shift+Enter 提交并推送）…'"
          :disabled="busy"
          @keydown="onCommitKeydown"
        />
        <div class="gp-commit-ops">
          <button
            class="emd-btn emd-btn-sm"
            :disabled="busy || aiDrafting || files.length === 0"
            title="让 AI 阅读当前真实 Diff 自动起草精准提交说明"
            @click="aiDraftCommitMsg"
          >
            <Icon name="zap" :size="11" />
            {{ aiDrafting ? "生成中…" : "AI 写说明" }}
          </button>
          <button
            class="emd-btn emd-btn-sm"
            :disabled="busy || aiReviewing || files.length === 0"
            title="让 AI 审查当前变更的潜在缺陷、安全边界与可读性"
            @click="aiReviewChanges"
          >
            <Icon name="search" :size="11" />
            {{ aiReviewing ? "拉取 Diff…" : "AI 审查" }}
          </button>
          <span class="gp-spacer" />
          <template v-if="currentKind === 'git'">
            <button
              class="emd-btn emd-btn-sm"
              :disabled="busy || (!amendCommit && !commitMsg.trim()) || (!amendCommit && files.length === 0)"
              @click="submitCommit(false)"
            >
              <Icon name="check" :size="11" />
              提交{{ selectedPaths.size > 0 ? ` (${selectedPaths.size})` : "" }}
            </button>
            <button
              class="emd-btn emd-btn-sm emd-btn-accent"
              :disabled="busy || (!amendCommit && !commitMsg.trim()) || (!amendCommit && files.length === 0)"
              title="提交并自动推送到远端 (commit + push)"
              @click="submitCommit(true)"
            >
              <Icon name="rocket" :size="11" />
              提交并推送
            </button>
          </template>
          <button
            v-else
            class="emd-btn emd-btn-sm emd-btn-accent"
            :disabled="busy || !commitMsg.trim() || files.length === 0"
            title="提交并同步推送到 SVN 服务器 (svn commit)"
            @click="submitCommit(true)"
          >
            <Icon name="rocket" :size="11" />
            提交并推送{{ selectedPaths.size > 0 ? ` (${selectedPaths.size})` : "" }}
          </button>
        </div>
      </div>
    </template>

    <!-- 视图 B：提交历史（Git Log / SVN Log，点击查看变更详情与 Diff） -->
    <template v-else>
      <div class="gp-list">
        <div v-if="!isRepo" class="gp-empty">{{ t("gt.notRepo") }}</div>
        <div v-else-if="logLoading" class="gp-empty">
          <span class="gp-dots"><i /><i /><i /></span> 正在读取提交历史…
        </div>
        <div v-else-if="commits.length === 0" class="gp-empty">暂无提交记录</div>
        <div
          v-for="c in commits"
          :key="c.hash + c.date"
          class="gp-commit-row"
          :title="`点击查看 ${c.hash} 的变更详情与 Diff`"
          @click="showCommitDetail(c)"
        >
          <div class="gp-cr-top">
            <span class="gp-cr-hash">{{ c.hash }}</span>
            <span class="gp-cr-date">{{ c.date }}</span>
            <button class="gp-op-btn" title="复制版本号" @click.stop="copyHash(c.hash)">
              <Icon name="copy" :size="11" />
            </button>
          </div>
          <div class="gp-cr-msg">{{ c.subject || "(无提交说明)" }}</div>
        </div>
      </div>
    </template>

    <!-- 右键菜单 -->
    <DropdownMenu
      :open="ctxMenu.visible"
      :x="ctxMenu.x"
      :y="ctxMenu.y"
      :items="ctxMenuItems"
      @select="onCtxSelect"
      @close="ctxMenu.visible = false"
    />

    <!-- Diff / 提交详情模态框 -->
    <transition name="emd-fade">
      <div v-if="diff.visible" class="emd-modal-bg" @click.self="diff.visible = false">
        <div class="emd-modal gp-diff-modal">
          <div class="gp-diff-head">
            <span class="gp-diff-title">{{ diff.path }}</span>
            <button class="gp-tool-btn" @click="diff.visible = false">
              <Icon name="x" :size="13" />
            </button>
          </div>
          <div class="gp-diff-body gp-diff-view-wrap">
            <DiffView :diff="diff.raw" :path="diff.path" />
          </div>
          <div class="gp-diff-actions">
            <button class="emd-btn" @click="copyDiff">
              <Icon name="copy" :size="12" /> {{ t("c.copy") }}
            </button>
            <button class="emd-btn" @click="askAiReviewDiff">
              <Icon name="search" :size="12" /> AI 审查改动
            </button>
            <button class="emd-btn emd-btn-accent" @click="askAiCommit">
              <Icon name="zap" :size="12" /> {{ t("gt.aiCommit") }}
            </button>
          </div>
        </div>
      </div>
    </transition>
  </div>
</template>

<script setup lang="ts">
import { computed, onMounted, reactive, ref, watch } from "vue";
import Icon from "../common/Icon.vue";
import DiffView from "../common/DiffView.vue";
import DropdownMenu, { type DropItem } from "../common/DropdownMenu.vue";
import { useEditorStore } from "../../stores/editor";
import { useUiStore, type OperationReport } from "../../stores/ui";
import { useAgentStore } from "../../stores/agent";
import { useVaultStore } from "../../stores/vault";
import { usePkgBatchStore } from "../../stores/pkgBatch";
import { api } from "../../ipc/tauri";
import { notifyVcsError, notifyVcsSuccess, reloadOpenTabsAfterVcs } from "../../lib/vcsActions";
import type { CommitInfo, VcsFileStatus } from "../../types";
import { t, tf } from "../../i18n";

const editor = useEditorStore();
const ui = useUiStore();
const agent = useAgentStore();
const vault = useVaultStore();
const pkgBatch = usePkgBatchStore();

const tab = ref<"changes" | "log">("changes");
const files = ref<VcsFileStatus[]>([]);
const selectedPaths = ref<Set<string>>(new Set());
let lastClickedFile = "";
const loading = ref(false);
const busy = ref(false);
const busyText = ref("");
const lastReport = ref<OperationReport | null>(null);
const lastConflicts = ref(0);
const isRepo = ref(true);
const repoRoot = ref<string | null>(null);
const ahead = ref(0);
const behind = ref(0);
const remoteUrl = ref("");
const expanded = ref<Set<string>>(new Set());

/** 目录树展示模式：默认开启「最小层级紧凑模式」（合并单链空目录并直达变更文件） */
const compactDirs = ref(true);
const flatMode = ref(false);
const fileQuery = ref("");
const statusFilter = ref("");

// 提交与 AI 起草/审查
const commitInputRef = ref<HTMLTextAreaElement>();
const commitMsg = ref("");
const amendCommit = ref(false);
const aiDrafting = ref(false);
const aiReviewing = ref(false);

// Git 分支 / SVN 切版抽屉
const branchBarOpen = ref(false);
const branches = ref<string[]>([]);
const pickBranch = ref("");
const newBranchName = ref("");
const svnPanelOpen = ref(false);
const svnTargetUrl = ref("");
const svnTargetRev = ref("");

// 提交历史
const commits = ref<CommitInfo[]>([]);
const logLoading = ref(false);

const currentKind = computed(() =>
  vault.vcsKind === "none" ? vault.vcsPreferred || "git" : vault.vcsKind,
);
const kindLabel = computed(() => (currentKind.value === "svn" ? "SVN" : "Git"));
const headLabel = computed(() => {
  const b = vault.vcsBranch;
  const r = vault.vcsRevision;
  if (b && r && currentKind.value === "svn") return `${b}@${r}`;
  if (b && r) return `${b} · ${r}`;
  return b || r || t("gt.title");
});

function toggleStatusFilter(st: string) {
  statusFilter.value = statusFilter.value === st ? "" : st;
}

const filteredFiles = computed<VcsFileStatus[]>(() => {
  const q = fileQuery.value.trim().toLowerCase();
  const st = statusFilter.value;
  return files.value.filter((f) => {
    if (st) {
      const norm = f.status === "?" ? "?" : f.status || "M";
      if (norm !== st) return false;
    }
    if (q && !f.path.toLowerCase().includes(q)) return false;
    return true;
  });
});

interface TreeNode {
  name: string;
  path: string;
  isDir: boolean;
  status?: string;
  fileCount: number;
  children: TreeNode[];
}

function buildTree(list: VcsFileStatus[]): TreeNode[] {
  const root: TreeNode = { name: "", path: "", isDir: true, fileCount: 0, children: [] };
  for (const f of list) {
    const parts = f.path.replace(/\\/g, "/").split("/").filter(Boolean);
    if (parts.length === 0) continue;
    let cur = root;
    cur.fileCount++;
    for (let i = 0; i < parts.length; i++) {
      const isLast = i === parts.length - 1;
      const name = parts[i];
      const path = parts.slice(0, i + 1).join("/");
      let child = cur.children.find((c) => c.name === name);
      if (!child) {
        child = {
          name,
          path,
          isDir: !isLast,
          fileCount: 0,
          children: [],
          status: isLast ? f.status : undefined,
        };
        cur.children.push(child);
      }
      child.fileCount++;
      cur = child;
    }
  }
  const sort = (n: TreeNode) => {
    n.children.sort((a, b) => {
      if (a.isDir !== b.isDir) return a.isDir ? -1 : 1;
      return a.name.localeCompare(b.name);
    });
    for (const c of n.children) sort(c);
  };
  sort(root);
  return compactDirs.value ? compactTreeNodes(root.children) : root.children;
}

/** 合并单子目录空链（如 code/trunk/szjs_saaspt_parent），缩减至最小有效层级 */
function compactTreeNodes(nodes: TreeNode[]): TreeNode[] {
  return nodes.map((node) => {
    if (!node.isDir) return node;
    let cur = node;
    const segs = [cur.name];
    while (cur.children.length === 1 && cur.children[0].isDir) {
      cur = cur.children[0];
      segs.push(cur.name);
    }
    return {
      ...cur,
      name: segs.join("/"),
      children: compactTreeNodes(cur.children),
    };
  });
}

interface FlatNode {
  name: string;
  path: string;
  depth: number;
  isDir: boolean;
  status?: string;
  fileCount?: number;
  dirHint?: string;
}

function flatten(nodes: TreeNode[], depth: number, out: FlatNode[]) {
  for (const n of nodes) {
    out.push({
      name: n.name,
      path: n.path,
      depth,
      isDir: n.isDir,
      status: n.status,
      fileCount: n.isDir ? n.fileCount : undefined,
    });
    if (n.isDir && expanded.value.has(n.path)) {
      flatten(n.children, depth + 1, out);
    }
  }
}

const fileTree = computed<TreeNode[]>(() => buildTree(filteredFiles.value));
const flatNodes = computed<FlatNode[]>(() => {
  if (flatMode.value) {
    return filteredFiles.value.map((f) => {
      const idx = f.path.lastIndexOf("/");
      return {
        name: idx >= 0 ? f.path.slice(idx + 1) : f.path,
        path: f.path,
        depth: 0,
        isDir: false,
        status: f.status,
        dirHint: idx > 0 ? f.path.slice(0, idx) : "",
      };
    });
  }
  const out: FlatNode[] = [];
  flatten(fileTree.value, 0, out);
  return out;
});

function collectDirPaths(nodes: TreeNode[], out: string[]) {
  for (const n of nodes) {
    if (n.isDir) out.push(n.path);
    if (n.children.length) collectDirPaths(n.children, out);
  }
}

function ensureDefaultExpand() {
  if (expanded.value.size > 0) return;
  const dirs: string[] = [];
  collectDirPaths(fileTree.value, dirs);
  // 紧凑最小层级下，变更不多于 200 个文件时默认全展开到最小层级，一眼看到所有改动文件
  if (compactDirs.value && files.value.length <= 200) {
    expanded.value = new Set(dirs);
    return;
  }
  const next = new Set<string>();
  for (const d of dirs) {
    if (dirs.length <= 24 || d.split("/").length <= 2) next.add(d);
  }
  expanded.value = next;
}

/** 展开最小层级：合并空中间目录并直达变更文件；已全展开时再次点击可切换回完整层级 */
function expandMinimal() {
  if (flatMode.value) flatMode.value = false;
  if (!compactDirs.value) {
    compactDirs.value = true;
    const dirs: string[] = [];
    collectDirPaths(fileTree.value, dirs);
    expanded.value = new Set(dirs);
    return;
  }
  if (!allExpanded.value) {
    const dirs: string[] = [];
    collectDirPaths(fileTree.value, dirs);
    expanded.value = new Set(dirs);
    return;
  }
  compactDirs.value = false;
  const dirs: string[] = [];
  collectDirPaths(fileTree.value, dirs);
  expanded.value = new Set(dirs);
}

const allExpanded = computed(() => {
  const dirs: string[] = [];
  collectDirPaths(fileTree.value, dirs);
  return dirs.length > 0 && dirs.every((d) => expanded.value.has(d));
});

function toggleAll() {
  if (allExpanded.value) {
    expanded.value = new Set();
  } else {
    const dirs: string[] = [];
    collectDirPaths(fileTree.value, dirs);
    expanded.value = new Set(dirs);
  }
}

function toggle(p: string) {
  const next = new Set(expanded.value);
  if (next.has(p)) next.delete(p);
  else next.add(p);
  expanded.value = next;
}

// 筛选时自动展开命中目录
watch([fileQuery, statusFilter], ([q, st]) => {
  if (q.trim() || st) {
    const dirs: string[] = [];
    collectDirPaths(fileTree.value, dirs);
    expanded.value = new Set(dirs);
  }
});

// ---- 勾选控制（单文件 / 整目录 / 全选） ----
const allChecked = computed(
  () => filteredFiles.value.length > 0 && filteredFiles.value.every((f) => selectedPaths.value.has(f.path)),
);

function toggleSelectAll() {
  if (allChecked.value) {
    const next = new Set(selectedPaths.value);
    for (const f of filteredFiles.value) next.delete(f.path);
    selectedPaths.value = next;
  } else {
    const next = new Set(selectedPaths.value);
    for (const f of filteredFiles.value) next.add(f.path);
    selectedPaths.value = next;
  }
}

function toggleFileCheck(path: string) {
  const next = new Set(selectedPaths.value);
  if (next.has(path)) next.delete(path);
  else next.add(path);
  selectedPaths.value = next;
}

function filesUnderDir(dirPath: string): string[] {
  const prefix = dirPath + "/";
  return filteredFiles.value.filter((f) => f.path.startsWith(prefix)).map((f) => f.path);
}

function isDirChecked(dirPath: string): boolean {
  const list = filesUnderDir(dirPath);
  return list.length > 0 && list.every((p) => selectedPaths.value.has(p));
}

function isDirPartial(dirPath: string): boolean {
  const list = filesUnderDir(dirPath);
  const hit = list.filter((p) => selectedPaths.value.has(p)).length;
  return hit > 0 && hit < list.length;
}

function toggleDirCheck(dirPath: string) {
  const list = filesUnderDir(dirPath);
  const next = new Set(selectedPaths.value);
  const checked = isDirChecked(dirPath);
  for (const p of list) {
    if (checked) next.delete(p);
    else next.add(p);
  }
  selectedPaths.value = next;
}

const defaultCommitTargets = computed(() =>
  files.value
    .map((f) => f.path)
    .filter((p) => p !== ".easyide" && !p.startsWith(".easyide/")),
);

const commitScopeLabel = computed(() => {
  if (selectedPaths.value.size > 0) return `已选 ${selectedPaths.value.size} 个文件`;
  const cnt = defaultCommitTargets.value.length;
  const skipped = files.value.length - cnt;
  if (skipped > 0) return `将提交 ${cnt} 项变更（已跳过 .easyide）`;
  return `将提交全部 ${cnt} 项变更`;
});

// ---- 状态与配色 ----
function badgeClass(s?: string): string {
  if (s === "A") return "a";
  if (s === "?") return "u";
  if (s === "D") return "d";
  if (s === "C") return "c";
  return "m";
}

function statusLabel(s?: string): string {
  if (s === "A") return "新增";
  if (s === "?") return "未纳入版本控制";
  if (s === "D") return "已删除";
  if (s === "C") return "冲突";
  if (s === "R") return "重命名";
  return "已修改";
}

function filterConflicts() {
  tab.value = "changes";
  statusFilter.value = "C";
}

// ---- 数据加载 ----
async function refresh(manual = false) {
  loading.value = true;
  try {
    const st = await api.vcsStatus(vault.vcsPreferred || null);
    isRepo.value = st.is_repo;
    repoRoot.value = st.repo_root ?? null;
    ahead.value = st.ahead ?? 0;
    behind.value = st.behind ?? 0;
    remoteUrl.value = st.remote_url ?? "";
    files.value = st.files.map((f) => ({
      ...f,
      path: f.path.replace(/\\/g, "/"),
    }));
    const alive = new Set(files.value.map((f) => f.path));
    const kept = new Set<string>();
    for (const p of selectedPaths.value) {
      if (alive.has(p)) kept.add(p);
    }
    selectedPaths.value = kept;
    ensureDefaultExpand();
    void vault.refreshVcs();
    if (tab.value === "log") void loadLog();
    if (manual) {
      ui.notify(
        files.value.length > 0
          ? `已刷新状态：共 ${files.value.length} 项本地变更`
          : "已刷新状态：工作区干净，无本地变更",
        "success",
      );
    }
  } catch (e) {
    isRepo.value = false;
    repoRoot.value = null;
    ahead.value = 0;
    behind.value = 0;
    remoteUrl.value = "";
    files.value = [];
    if (manual) {
      ui.notify(`刷新版本控制状态失败：${e}`, "error");
    }
  } finally {
    loading.value = false;
  }
}

async function switchTo(kind: "git" | "svn") {
  expanded.value = new Set();
  selectedPaths.value = new Set();
  branchBarOpen.value = false;
  svnPanelOpen.value = false;
  await vault.switchVcs(kind);
  await refresh();
}

async function openLogTab() {
  tab.value = "log";
  await loadLog();
}

async function loadLog() {
  logLoading.value = true;
  try {
    commits.value = await api.vcsLog(40, vault.vcsPreferred || null);
  } catch {
    commits.value = [];
  } finally {
    logLoading.value = false;
  }
}

function copyText(txt: string, msg: string) {
  void navigator.clipboard.writeText(txt);
  ui.notify(msg, "success");
}

function copyHash(h: string) {
  copyText(h, `已复制版本：${h}`);
}

async function showCommitDetail(c: CommitInfo) {
  diff.path = `${c.hash} · ${c.subject || "(无说明)"}`;
  diff.raw = "正在加载提交详情…";
  diff.visible = true;
  try {
    const res = await api.vcsExecAction("show_commit", [], null, c.hash, vault.vcsPreferred || null);
    diff.raw = res.output || "（该提交无文本差异）";
  } catch (e) {
    diff.raw = String(e);
  }
}

// ---- Git / SVN 写操作执行 ----
const ACT_LABEL: Record<string, string> = {
  update: "SVN 更新",
  update_rev: "SVN 切换版本",
  pull: "Git 拉取",
  pull_rebase: "Git Rebase 拉取",
  push: "Git 推送",
  fetch: "Git 抓取",
  add: "加入版本控制",
  unstage: "取消暂存",
  commit: "提交更改",
  commit_push: "提交并推送",
  commit_amend: "追加提交 (Amend)",
  commit_amend_push: "追加提交并推送",
  revert: "还原更改",
  cleanup: "SVN 清理锁",
  stash: "储藏更改",
  stash_pop: "恢复储藏",
  checkout: "切换分支",
  create_branch: "新建分支",
  merge: "合并分支",
  delete_branch: "删除分支",
  switch: "SVN 切换分支",
  ignore: "加入忽略列表",
  lock: "SVN 锁定文件",
  unlock: "SVN 解锁文件",
  delete_keep_local: "移出 SVN 控制（保留本地）",
  resolve_mine: "采用本地版本解决冲突",
  resolve_theirs: "采用远端版本解决冲突",
};

async function execVcs(
  action: string,
  paths: string[],
  opts?: { message?: string; branch?: string },
): Promise<boolean> {
  const label = ACT_LABEL[action] ?? action;
  const scopeHint = paths.length > 0 ? `（${paths.length} 个文件）` : "";
  const progress = `正在执行 ${label}${scopeHint}…`;
  busy.value = true;
  busyText.value = progress;
  ui.busyTask = progress;
  try {
    const res = await api.vcsExecAction(
      action,
      paths,
      opts?.message ?? null,
      opts?.branch ?? null,
      vault.vcsPreferred || null,
    );
    await refresh();
    if (
      [
        "update",
        "update_rev",
        "pull",
        "pull_rebase",
        "revert",
        "stash",
        "stash_pop",
        "checkout",
        "create_branch",
        "merge",
        "switch",
      ].includes(action)
    ) {
      await vault.refreshTree();
      await reloadOpenTabsAfterVcs(paths, paths.length === 0 || action !== "revert");
    }
    lastConflicts.value = res.conflicts ?? 0;
    lastReport.value = notifyVcsSuccess(label, res);
    return true;
  } catch (err) {
    lastConflicts.value = 0;
    lastReport.value = notifyVcsError(label, err);
    return false;
  } finally {
    busy.value = false;
    busyText.value = "";
    ui.busyTask = "";
  }
}

async function revertPaths(paths: string[]) {
  if (!paths.length) return;
  const preview = paths.length > 3 ? `${paths.slice(0, 3).join("、")} 等 ${paths.length} 个文件` : paths.join("、");
  if (!(await ui.confirm(`确定还原「${preview}」？未提交的本地修改将被丢弃！`, { title: "还原更改", danger: true }))) return;
  await execVcs("revert", paths);
}

function quickPushAction() {
  if (commitMsg.value.trim()) {
    void submitCommit(true);
    return;
  }
  tab.value = "changes";
  commitInputRef.value?.focus();
  ui.notify("请先在底部输入提交说明，按 Ctrl+Enter 即可提交并推送", "info");
}

function onCommitKeydown(e: KeyboardEvent) {
  if (!(e.ctrlKey || e.metaKey) || e.key !== "Enter") return;
  e.preventDefault();
  if (currentKind.value === "svn" || e.shiftKey) {
    void submitCommit(true);
  } else {
    void submitCommit(false);
  }
}

async function submitCommit(andPush: boolean) {
  const msg = commitMsg.value.trim();
  const isAmend = currentKind.value === "git" && amendCommit.value;
  if (!isAmend && !msg) {
    ui.notify("请先输入提交说明", "error");
    commitInputRef.value?.focus();
    return;
  }
  const targets =
    selectedPaths.value.size > 0
      ? [...selectedPaths.value]
      : defaultCommitTargets.value;
  if (!isAmend && targets.length === 0) {
    ui.notify("没有可提交的文件（如需提交 .easyide 请手动勾选）", "info");
    return;
  }
  const action = isAmend
    ? andPush
      ? "commit_amend_push"
      : "commit_amend"
    : andPush
      ? "commit_push"
      : "commit";
  const ok = await execVcs(action, targets, { message: msg });
  if (ok) {
    commitMsg.value = "";
    amendCommit.value = false;
    selectedPaths.value = new Set();
  }
}

const LOCKFILE_RE = /(?:^|\/)(?:package-lock\.json|pnpm-lock\.yaml|yarn\.lock|Cargo\.lock|poetry\.lock|composer\.lock)$/i;

/** 并发抓取待提交变更的真实 Diff 片段（跳过锁文件、单文件截断与总量限额，兼顾速度与精准度） */
async function collectRealDiffSummary(
  list: VcsFileStatus[],
  maxTotalChars = 4800,
): Promise<{ fileList: string; diffText: string }> {
  const fileList = list
    .slice(0, 30)
    .map((f) => `${f.status} ${f.path}`)
    .join("\n");
  const candidates = list
    .filter((f) => f.status !== "?" && !LOCKFILE_RE.test(f.path))
    .slice(0, 8);
  const chunks = await Promise.all(
    candidates.map(async (f) => {
      try {
        const raw = await api.vcsDiff(f.path, vault.vcsPreferred || null);
        if (!raw || !raw.trim()) return "";
        const clipped = raw.length > 1200 ? raw.slice(0, 1200) + "\n... (truncated)" : raw;
        return `### ${f.path}\n${clipped}`;
      } catch {
        return "";
      }
    }),
  );
  let diffText = "";
  for (const c of chunks) {
    if (!c) continue;
    if (diffText.length + c.length > maxTotalChars) {
      const remain = maxTotalChars - diffText.length;
      if (remain > 200) diffText += "\n" + c.slice(0, remain) + "\n... (truncated)";
      break;
    }
    diffText += (diffText ? "\n\n" : "") + c;
  }
  return { fileList, diffText };
}

async function aiDraftCommitMsg() {
  const list =
    selectedPaths.value.size > 0
      ? files.value.filter((f) => selectedPaths.value.has(f.path))
      : files.value.filter((f) => f.path !== ".easyide" && !f.path.startsWith(".easyide/"));
  if (!list.length) return;
  aiDrafting.value = true;
  try {
    const { fileList, diffText } = await collectRealDiffSummary(list, 4500);
    const body = diffText
      ? `变更文件：\n${fileList}\n\n关键 Diff：\n\`\`\`diff\n${diffText}\n\`\`\``
      : `变更文件：\n${fileList}`;
    const reply = await api.aiChat(
      `请结合以下真实代码变更，用简体中文写一条简洁、准确、具体的提交说明（1行，不超过50字，符合常规提交语义如 feat:/fix:/perf:/refactor:，不要引号、不要前缀解释，直接输出提交说明本身）：\n\n${body}`,
    );
    commitMsg.value = reply.trim().replace(/^["'`]+|["'`]+$/g, "").split("\n")[0].trim();
    if (commitMsg.value) ui.notify("已结合 Diff 生成提交说明", "success");
  } catch (e) {
    ui.notify(`AI 生成提交说明失败：${e}`, "error");
  } finally {
    aiDrafting.value = false;
  }
}

async function aiReviewChanges() {
  const list =
    selectedPaths.value.size > 0
      ? files.value.filter((f) => selectedPaths.value.has(f.path))
      : files.value.filter((f) => f.path !== ".easyide" && !f.path.startsWith(".easyide/"));
  if (!list.length) return;
  aiReviewing.value = true;
  try {
    const { fileList, diffText } = await collectRealDiffSummary(list, 6500);
    agent.openPanel();
    const prompt = diffText
      ? `请作为资深工程师审查以下即将提交的 ${kindLabel.value} 变更，按「潜在缺陷 / 边界与安全 / 性能与可读性 / 改进建议」分点指出真正重要的问题（若无明显问题请简短说明通过）：\n\n变更文件：\n${fileList}\n\n\`\`\`diff\n${diffText}\n\`\`\``
      : `当前待提交的 ${kindLabel.value} 变更文件如下（含新增未跟踪文件），请帮我做提交前检查并提示需要注意的风险：\n\n${fileList}`;
    void agent.run(prompt);
  } catch (e) {
    ui.notify(`拉取变更 Diff 失败：${e}`, "error");
  } finally {
    aiReviewing.value = false;
  }
}

async function toggleBranchBar() {
  branchBarOpen.value = !branchBarOpen.value;
  if (branchBarOpen.value) {
    try {
      branches.value = await api.vcsBranches(vault.vcsPreferred || null);
      pickBranch.value = branches.value[0] || vault.vcsBranch;
    } catch {
      branches.value = [];
    }
  }
}

async function checkoutSelectedBranch() {
  if (!pickBranch.value) return;
  const ok = await execVcs("checkout", [], { branch: pickBranch.value });
  if (ok) branchBarOpen.value = false;
}

async function mergeSelectedBranch() {
  if (!pickBranch.value) return;
  const okConfirm = await ui.confirm(
    `确定将分支「${pickBranch.value}」合并到当前分支「${vault.vcsBranch}」？`,
    { title: "合并分支" },
  );
  if (!okConfirm) return;
  const ok = await execVcs("merge", [], { branch: pickBranch.value });
  if (ok) branchBarOpen.value = false;
}

async function deleteSelectedBranch() {
  if (!pickBranch.value) return;
  const okConfirm = await ui.confirm(`确定删除本地分支「${pickBranch.value}」？`, {
    title: "删除分支",
    danger: true,
  });
  if (!okConfirm) return;
  const ok = await execVcs("delete_branch", [], { branch: pickBranch.value });
  if (ok) {
    branches.value = await api.vcsBranches(vault.vcsPreferred || null);
    pickBranch.value = branches.value[0] || vault.vcsBranch;
  }
}

async function createNewBranch() {
  const b = newBranchName.value.trim();
  if (!b) return;
  const ok = await execVcs("create_branch", [], { branch: b });
  if (ok) {
    newBranchName.value = "";
    branchBarOpen.value = false;
  }
}

async function svnSwitch() {
  const url = svnTargetUrl.value.trim();
  if (!url) return;
  const okConfirm = await ui.confirm(`确定切换 SVN 工作副本到「${url}」？`, { title: "SVN 切换分支" });
  if (!okConfirm) return;
  const ok = await execVcs("switch", [], { branch: url });
  if (ok) svnPanelOpen.value = false;
}

async function svnMerge() {
  const url = svnTargetUrl.value.trim();
  if (!url) return;
  const okConfirm = await ui.confirm(`确定从「${url}」合并更改到当前工作副本？`, { title: "SVN 合并" });
  if (!okConfirm) return;
  const ok = await execVcs("merge", [], { branch: url });
  if (ok) svnPanelOpen.value = false;
}

async function svnUpdateRev() {
  const rev = svnTargetRev.value.trim();
  if (!rev) return;
  const ok = await execVcs("update_rev", [], { branch: rev });
  if (ok) {
    svnTargetRev.value = "";
    svnPanelOpen.value = false;
  }
}

// ---- 节点点击与右键菜单 ----
function onNodeClick(n: FlatNode, ev: MouseEvent) {
  if (n.isDir) {
    toggle(n.path);
    return;
  }
  if (ev.ctrlKey || ev.metaKey) {
    toggleFileCheck(n.path);
    lastClickedFile = n.path;
    return;
  }
  if (ev.shiftKey && lastClickedFile) {
    const leafPaths = flatNodes.value.filter((x) => !x.isDir).map((x) => x.path);
    const a = leafPaths.indexOf(lastClickedFile);
    const b = leafPaths.indexOf(n.path);
    if (a !== -1 && b !== -1) {
      const next = new Set(selectedPaths.value);
      const [lo, hi] = a < b ? [a, b] : [b, a];
      for (let i = lo; i <= hi; i++) next.add(leafPaths[i]);
      selectedPaths.value = next;
      return;
    }
  }
  lastClickedFile = n.path;
  if (n.status === "D") {
    void showDiffByPath(n.path);
  } else {
    void editor.openNote(n.path);
    ui.view = "editor";
  }
}

const ctxMenu = reactive({
  visible: false,
  x: 0,
  y: 0,
  node: null as FlatNode | null,
});

function openNodeMenu(ev: MouseEvent, n: FlatNode) {
  ctxMenu.x = ev.clientX;
  ctxMenu.y = ev.clientY;
  ctxMenu.node = n;
  ctxMenu.visible = true;
}

const ctxMenuItems = computed<DropItem[]>(() => {
  const n = ctxMenu.node;
  if (!n) return [];
  if (n.isDir) {
    const dirFiles = filesUnderDir(n.path);
    const items: DropItem[] = [
      { key: "dir-check", label: isDirChecked(n.path) ? "取消勾选该目录" : `勾选该目录 (${dirFiles.length})`, icon: "check" },
    ];
    if (currentKind.value === "svn") {
      items.push({ key: "dir-update", label: "更新该目录 (svn update)", icon: "download" });
    }
    items.push(
      { key: "dir-ignore", label: currentKind.value === "svn" ? "加入 svn:ignore 忽略" : "加入 .gitignore 忽略", icon: "x" },
      { key: "dir-revert", label: "还原该目录变更 (Revert)", icon: "refresh-cw", danger: true },
      { key: "sep-d", label: "", separator: true },
      { key: "dir-batch", label: "将目录下变更加入打包批次", icon: "archive" },
    );
    return items;
  }
  const items: DropItem[] = [{ key: "diff", label: t("gt.diff"), icon: "file-diff" }];
  if (n.status !== "D") {
    items.push(
      { key: "open", label: "打开文件", icon: "file-text" },
      { key: "ai-add", label: "加入 AI 对话上下文", icon: "zap" },
    );
  }
  items.push({ key: "sep-1", label: "", separator: true });
  if (n.status === "?") {
    items.push(
      { key: "add", label: "加入版本控制 (Add)", icon: "plus" },
      { key: "ignore", label: currentKind.value === "svn" ? "加入 svn:ignore 忽略" : "加入 .gitignore 忽略", icon: "x" },
    );
  } else {
    if (currentKind.value === "git") {
      items.push({ key: "unstage", label: "取消暂存 (Unstage)", icon: "minus" });
    } else {
      items.push(
        { key: "svn-update-one", label: "更新该文件 (svn update)", icon: "download" },
        { key: "svn-lock", label: "锁定文件 (svn lock)", icon: "pin" },
        { key: "svn-unlock", label: "解锁文件 (svn unlock)", icon: "x" },
        { key: "svn-rm-keep", label: "移出 SVN（保留本地文件）", icon: "trash-2" },
      );
    }
    items.push({ key: "revert", label: "还原撤销修改 (Revert)", icon: "refresh-cw", danger: true });
  }
  if (n.status === "C") {
    items.push(
      { key: "resolve_mine", label: "解决冲突：保留本地", icon: "check" },
      { key: "resolve_theirs", label: "解决冲突：采用远端", icon: "download" },
    );
  }
  items.push({ key: "sep-2", label: "", separator: true });
  const batchTargets =
    selectedPaths.value.has(n.path) && selectedPaths.value.size > 1
      ? selectedPaths.value.size
      : 1;
  items.push({
    key: "batch-add",
    label: batchTargets > 1 ? `将已选 ${batchTargets} 项加入打包批次` : "加入打包批次",
    icon: "archive",
  });
  return items;
});

async function onCtxSelect(key: string) {
  ctxMenu.visible = false;
  const n = ctxMenu.node;
  if (!n) return;
  if (key === "dir-check") {
    toggleDirCheck(n.path);
  } else if (key === "dir-update") {
    await execVcs("update", [n.path]);
  } else if (key === "dir-ignore") {
    await execVcs("ignore", [n.path]);
  } else if (key === "dir-revert") {
    await revertPaths(filesUnderDir(n.path));
  } else if (key === "dir-batch") {
    const targets = filesUnderDir(n.path).filter((p) => {
      const f = files.value.find((x) => x.path === p);
      return f && f.status !== "D";
    });
    await addPathsToBatch(targets);
  } else if (key === "diff") {
    await showDiffByPath(n.path);
  } else if (key === "open") {
    void editor.openNote(n.path);
    ui.view = "editor";
  } else if (key === "ai-add") {
    const name = n.path.split("/").pop() || n.path;
    agent.attachFiles([{ name, path: n.path, kind: n.path.toLowerCase().endsWith(".md") ? "note" : "code" }]);
    ui.notify(`已将「${name}」加入 AI 对话`, "success");
  } else if (key === "add" || key === "unstage" || key === "ignore") {
    await execVcs(key, [n.path]);
  } else if (key === "svn-update-one") {
    await execVcs("update", [n.path]);
  } else if (key === "svn-lock") {
    await execVcs("lock", [n.path]);
  } else if (key === "svn-unlock") {
    await execVcs("unlock", [n.path]);
  } else if (key === "svn-rm-keep") {
    if (await ui.confirm(`确定将「${n.path}」移出 SVN 版本控制（本地文件将保留）？`, { title: "移出版本控制", danger: true })) {
      await execVcs("delete_keep_local", [n.path]);
    }
  } else if (key === "revert") {
    await revertPaths([n.path]);
  } else if (key === "resolve_mine" || key === "resolve_theirs") {
    await execVcs(key, [n.path]);
  } else if (key === "batch-add") {
    const targets =
      selectedPaths.value.has(n.path) && selectedPaths.value.size > 1
        ? [...selectedPaths.value]
        : [n.path];
    await addPathsToBatch(targets);
  }
}

async function addPathsToBatch(paths: string[]) {
  const valid = paths.filter((p) => files.value.find((f) => f.path === p)?.status !== "D");
  if (!valid.length) {
    ui.notify("没有可加入打包批次的非删除文件", "info");
    return;
  }
  try {
    const res = await pkgBatch.addFiles(valid);
    ui.notify(`已加入批次「${res.batch.name}」（新增 ${res.added} 项，共 ${res.total} 项）`, "success");
  } catch (e) {
    ui.notify(`加入批次失败：${e}`, "error");
  }
}

function addSelectedToBatch() {
  void addPathsToBatch([...selectedPaths.value]);
}

function addAllToBatch() {
  void addPathsToBatch(files.value.filter((f) => f.status !== "D").map((f) => f.path));
}

// ---- Diff 模态框 ----
const diff = reactive({ visible: false, path: "", raw: "" });

async function showDiffByPath(path: string) {
  diff.path = path;
  diff.raw = "";
  diff.visible = true;
  try {
    diff.raw = await api.vcsDiff(path, vault.vcsPreferred || null);
  } catch (e) {
    diff.raw = String(e);
  }
}

function copyDiff() {
  void navigator.clipboard.writeText(diff.raw);
  ui.notify("已复制 Diff 内容", "success");
}

function askAiReviewDiff() {
  diff.visible = false;
  agent.openPanel();
  void agent.run(
    `请帮我深度审查以下 ${kindLabel.value} 变更（${diff.path}），指出潜在 Bug、边界漏洞、性能或可维护性问题，并给出具体修改建议：\n\n\`\`\`diff\n${diff.raw.slice(0, 6500)}\n\`\`\``,
  );
}

function askAiCommit() {
  diff.visible = false;
  agent.openPanel();
  void agent.run(
    `请根据以下 ${kindLabel.value} 变更（${diff.path}），帮我审查改动并给出一条简洁准确的中文提交信息：\n\n\`\`\`diff\n${diff.raw.slice(0, 6000)}\n\`\`\``,
  );
}

watch(
  () => vault.root,
  () => {
    expanded.value = new Set();
    selectedPaths.value = new Set();
    commits.value = [];
    void refresh();
  },
);

watch(
  () => ui.pendingVcsDiffPath,
  (p) => {
    if (!p) return;
    ui.pendingVcsDiffPath = "";
    void showDiffByPath(p);
  },
  { immediate: true },
);

onMounted(() => {
  void refresh();
});
</script>

<style scoped>
.gp-panel {
  height: 100%;
  display: flex;
  flex-direction: column;
  overflow: hidden;
  font-size: var(--font-ui-size);
}
.gp-head {
  gap: 4px;
  padding: 0 8px;
}
.gp-kind {
  font-weight: 700;
  color: var(--interactive-accent);
  font-size: var(--font-ui-smaller);
}
.gp-branch {
  flex: 1;
  min-width: 0;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
  font-size: var(--font-ui-smaller);
  color: var(--text-muted);
}
.gp-count {
  font-size: var(--font-ui-smaller);
  color: var(--text-faint);
}
.gp-tool-btn {
  width: 22px;
  height: 22px;
  display: inline-flex;
  align-items: center;
  justify-content: center;
  border-radius: var(--radius-s);
  color: var(--text-muted);
  transition: background var(--anim-hover), color var(--anim-hover), transform var(--anim-press);
}
.gp-tool-btn:hover:not(:disabled) {
  background: var(--background-modifier-hover);
  color: var(--text-normal);
}
.gp-tool-btn.is-on {
  background: var(--interactive-accent-hover-alt);
  color: var(--interactive-accent);
}
.gp-tool-btn:disabled {
  opacity: 0.4;
}

.gp-top-tabs {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 6px;
  padding: 5px 8px;
  border-bottom: 1px solid var(--background-modifier-border);
  flex-shrink: 0;
}
.gp-kind-seg,
.gp-view-seg {
  display: inline-flex;
  gap: 2px;
}
.gp-kind-btn,
.gp-view-btn {
  height: 24px;
  padding: 0 8px;
  border-radius: var(--radius-s);
  font-size: var(--font-ui-smaller);
  color: var(--text-muted);
  transition: background var(--anim-hover), color var(--anim-hover), transform var(--anim-press);
}
.gp-kind-btn:hover,
.gp-view-btn:hover {
  background: var(--background-modifier-hover);
  color: var(--text-normal);
}
.gp-kind-btn.is-active,
.gp-view-btn.is-active {
  background: var(--background-modifier-active-hover);
  color: var(--text-normal);
  font-weight: 600;
}

/* Git / SVN 内置命令条 */
.gp-cmd-bar {
  display: flex;
  flex-wrap: wrap;
  gap: 4px;
  padding: 6px 8px;
  border-bottom: 1px solid var(--background-modifier-border);
  background: var(--background-primary-alt);
  flex-shrink: 0;
}
.gp-cmd-btn {
  height: 25px;
  padding: 0 7px;
  display: inline-flex;
  align-items: center;
  gap: 4px;
  border-radius: var(--radius-s);
  border: 1px solid var(--background-modifier-border);
  background: var(--background-primary);
  color: var(--text-normal);
  font-size: var(--font-ui-smaller);
  transition: background var(--anim-hover), border-color var(--anim-hover), color var(--anim-hover), transform var(--anim-press);
}
.gp-cmd-btn:hover:not(:disabled) {
  border-color: var(--interactive-accent);
  background: var(--background-modifier-hover);
}
.gp-cmd-btn.is-accent {
  border-color: var(--interactive-accent);
  background: var(--interactive-accent-hover-alt);
  color: var(--text-normal);
}
.gp-cmd-btn.is-on {
  border-color: var(--interactive-accent);
  color: var(--interactive-accent);
  background: var(--background-modifier-active-hover);
}
.gp-cmd-btn.is-danger:hover:not(:disabled) {
  border-color: var(--text-error);
  color: var(--text-error);
}
.gp-cmd-btn:disabled {
  opacity: 0.4;
}
.gp-sync-badge {
  font-family: var(--font-mono);
  font-size: 10px;
  font-weight: 700;
  color: var(--interactive-accent);
}

/* 最近一次操作结果反馈条 */
.gp-res-bar {
  display: flex;
  align-items: center;
  gap: 5px;
  padding: 5px 8px;
  border-bottom: 1px solid var(--background-modifier-border);
  border-left: 3px solid var(--text-success);
  background: var(--background-primary);
  font-size: var(--font-ui-smaller);
  color: var(--text-normal);
  flex-shrink: 0;
}
.gp-res-bar.is-warning {
  border-left-color: var(--text-warning);
}
.gp-res-bar.is-error {
  border-left-color: var(--text-error);
}
.gp-res-ic {
  flex-shrink: 0;
  color: var(--text-success);
}
.gp-res-bar.is-warning .gp-res-ic {
  color: var(--text-warning);
}
.gp-res-bar.is-error .gp-res-ic {
  color: var(--text-error);
}
.gp-res-txt {
  flex: 1;
  min-width: 0;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}
.gp-res-dur {
  color: var(--text-faint);
  font-size: 10px;
  flex-shrink: 0;
}
.gp-res-btn {
  flex-shrink: 0;
  padding: 1px 6px;
  border-radius: var(--radius-s);
  border: 1px solid var(--background-modifier-border);
  background: var(--background-secondary);
  color: var(--text-accent);
  font-size: 11px;
  transition: background var(--anim-hover), transform var(--anim-press);
}
.gp-res-btn:hover {
  background: var(--background-modifier-hover);
}
.gp-res-btn.is-warn {
  color: var(--text-warning);
  border-color: var(--text-warning);
}
.gp-res-btn:active {
  transform: scale(0.95);
}
.gp-res-x {
  flex-shrink: 0;
  width: 18px;
  height: 18px;
  border-radius: var(--radius-s);
  display: inline-flex;
  align-items: center;
  justify-content: center;
  color: var(--text-faint);
}
.gp-res-x:hover {
  background: var(--background-modifier-hover);
  color: var(--text-normal);
}

/* Git 分支 / SVN 切版抽屉 */
.gp-branch-bar {
  display: flex;
  flex-direction: column;
  gap: 5px;
  padding: 6px 8px;
  border-bottom: 1px solid var(--background-modifier-border);
  background: var(--background-primary);
  flex-shrink: 0;
}
.gp-url-row {
  display: flex;
  align-items: center;
  gap: 5px;
  padding: 3px 6px;
  border-radius: var(--radius-s);
  background: var(--background-secondary);
  color: var(--text-faint);
  font-size: 11px;
  font-family: var(--font-mono);
  cursor: pointer;
}
.gp-url-row:hover {
  color: var(--text-normal);
}
.gp-url-txt {
  flex: 1;
  min-width: 0;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}
.gp-branch-row {
  display: flex;
  gap: 4px;
  align-items: center;
}
.gp-branch-sel,
.gp-branch-in {
  flex: 1;
  min-width: 0;
  height: 25px;
  font-size: var(--font-ui-smaller);
  padding: 0 6px;
}
.gp-mini-btn {
  height: 25px;
  padding: 0 8px;
  border-radius: var(--radius-s);
  border: 1px solid var(--background-modifier-border);
  background: var(--background-secondary);
  color: var(--text-normal);
  font-size: var(--font-ui-smaller);
  flex-shrink: 0;
  transition: background var(--anim-hover), transform var(--anim-press);
}
.gp-mini-btn.is-accent {
  background: var(--interactive-accent);
  border-color: var(--interactive-accent);
  color: var(--text-on-accent);
}
.gp-mini-btn.is-danger:hover:not(:disabled) {
  border-color: var(--text-error);
  color: var(--text-error);
}
.gp-mini-btn:disabled {
  opacity: 0.4;
}

.gp-nested {
  display: flex;
  align-items: center;
  gap: 5px;
  padding: 4px 8px;
  font-size: var(--font-ui-smaller);
  color: var(--text-faint);
  border-bottom: 1px solid var(--background-modifier-border);
  flex-shrink: 0;
}
.gp-busy-bar {
  display: flex;
  align-items: center;
  gap: 6px;
  padding: 5px 8px;
  font-size: var(--font-ui-smaller);
  color: var(--interactive-accent);
  background: var(--interactive-accent-hover-alt);
  border-bottom: 1px solid var(--background-modifier-border);
  flex-shrink: 0;
}

/* 筛选栏 */
.gp-filter-bar {
  display: flex;
  align-items: center;
  gap: 5px;
  padding: 4px 8px;
  border-bottom: 1px solid var(--background-modifier-border);
  flex-shrink: 0;
}
.gp-filter-ic {
  color: var(--text-faint);
  flex-shrink: 0;
}
.gp-filter-in {
  flex: 1;
  min-width: 0;
  height: 22px;
  border: none;
  background: transparent;
  padding: 0;
  font-size: var(--font-ui-smaller);
}
.gp-filter-in:focus {
  border-color: transparent;
}
.gp-filter-x {
  color: var(--text-faint);
  padding: 2px;
  border-radius: var(--radius-s);
}
.gp-filter-x:hover {
  color: var(--text-normal);
  background: var(--background-modifier-hover);
}

/* 全选 + 状态图例筛选条 */
.gp-sel-bar {
  display: flex;
  align-items: center;
  gap: 6px;
  padding: 4px 8px;
  border-bottom: 1px solid var(--background-modifier-border);
  font-size: var(--font-ui-smaller);
  color: var(--text-muted);
  flex-shrink: 0;
}
.gp-sel-all {
  display: inline-flex;
  align-items: center;
  gap: 5px;
  cursor: pointer;
}
.gp-legend {
  margin-left: auto;
  display: inline-flex;
  gap: 2px;
}
.lg-btn {
  width: 18px;
  height: 18px;
  border-radius: var(--radius-s);
  font-family: var(--font-mono);
  font-weight: 700;
  font-size: 11px;
  display: inline-flex;
  align-items: center;
  justify-content: center;
  opacity: 0.72;
  transition: background var(--anim-hover), opacity var(--anim-hover);
}
.lg-btn:hover,
.lg-btn.is-on {
  opacity: 1;
  background: var(--background-modifier-hover);
}
.lg-btn.is-on {
  outline: 1px solid currentColor;
}
.lg-m {
  color: var(--vcs-modified);
}
.lg-a {
  color: var(--vcs-added);
}
.lg-u {
  color: var(--vcs-untracked);
}
.lg-d {
  color: var(--vcs-deleted);
}
.gp-batch-pill {
  display: inline-flex;
  align-items: center;
  gap: 3px;
  height: 22px;
  padding: 0 7px;
  border-radius: var(--radius-s);
  border: 1px solid var(--interactive-accent);
  background: var(--interactive-accent-hover-alt);
  color: var(--text-accent);
  font-size: 11px;
  transition: transform var(--anim-press);
}

.gp-list {
  flex: 1;
  min-height: 0;
  overflow-y: auto;
  padding: 4px;
}
.gp-empty {
  display: flex;
  align-items: center;
  justify-content: center;
  gap: 6px;
  padding: 28px 10px;
  color: var(--text-faint);
  font-size: var(--font-ui-smaller);
  text-align: center;
}
.gp-node {
  gap: 5px;
  font-size: var(--font-ui-size);
}
.gp-file-cb {
  flex-shrink: 0;
  cursor: pointer;
}
.gp-chevron,
.gp-diricon {
  color: var(--text-faint);
  flex-shrink: 0;
}
.gp-name {
  flex: 1;
  min-width: 0;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}
.gp-dir-cnt {
  flex-shrink: 0;
  font-size: 10px;
  color: var(--text-faint);
  padding: 0 4px;
}
.gp-dir-hint {
  flex-shrink: 1;
  max-width: 96px;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
  font-size: 11px;
  color: var(--text-faint);
}
.gp-node.st-m .gp-name {
  color: var(--vcs-modified);
}
.gp-node.st-a .gp-name {
  color: var(--vcs-added);
}
.gp-node.st-u .gp-name {
  color: var(--vcs-untracked);
}
.gp-node.st-c .gp-name {
  color: var(--vcs-conflict);
  font-weight: 600;
}
.gp-node.st-d .gp-name {
  color: var(--vcs-deleted);
  text-decoration: line-through;
}
.gp-badge {
  font-family: var(--font-mono);
  font-size: 11px;
  font-weight: 700;
  padding: 0 4px;
  flex-shrink: 0;
}
.gp-badge.s-m {
  color: var(--vcs-modified);
}
.gp-badge.s-a {
  color: var(--vcs-added);
}
.gp-badge.s-u {
  color: var(--vcs-untracked);
}
.gp-badge.s-d {
  color: var(--vcs-deleted);
}
.gp-badge.s-c {
  color: var(--vcs-conflict);
}
.gp-row-ops {
  display: inline-flex;
  gap: 2px;
  opacity: 0;
  flex-shrink: 0;
  transition: opacity var(--anim-hover);
}
.gp-node:hover .gp-row-ops {
  opacity: 1;
}
.gp-op-btn {
  width: 20px;
  height: 20px;
  display: inline-flex;
  align-items: center;
  justify-content: center;
  border-radius: var(--radius-s);
  color: var(--text-muted);
  transition: background var(--anim-hover), color var(--anim-hover), transform var(--anim-press);
}
.gp-op-btn:hover {
  background: var(--background-modifier-active-hover);
  color: var(--text-normal);
}
.gp-op-btn.is-danger:hover {
  color: var(--text-error);
}

/* 底部提交与推送区 */
.gp-commit-box {
  border-top: 1px solid var(--background-modifier-border);
  padding: 7px 8px 8px;
  display: flex;
  flex-direction: column;
  gap: 5px;
  background: var(--background-secondary);
  flex-shrink: 0;
}
.gp-commit-meta {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 6px;
  font-size: 11px;
  color: var(--text-faint);
}
.gp-commit-scope {
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}
.gp-amend-chk {
  display: inline-flex;
  align-items: center;
  gap: 4px;
  cursor: pointer;
  color: var(--text-muted);
  flex-shrink: 0;
}
.gp-commit-in {
  width: 100%;
  resize: vertical;
  padding: 6px 8px;
  border-radius: var(--radius-s);
  border: 1px solid var(--background-modifier-border);
  background: var(--background-primary);
  color: var(--text-normal);
  font-size: var(--font-ui-size);
  line-height: 1.5;
}
.gp-commit-ops {
  display: flex;
  align-items: center;
  gap: 5px;
  flex-wrap: wrap;
}
.gp-spacer {
  flex: 1;
}

/* 提交历史列表 */
.gp-commit-row {
  padding: 7px 8px;
  border-bottom: 1px solid var(--background-modifier-border);
  cursor: pointer;
  border-radius: var(--radius-s);
  transition: background var(--anim-hover);
}
.gp-commit-row:hover {
  background: var(--background-modifier-hover);
}
.gp-cr-top {
  display: flex;
  align-items: center;
  gap: 6px;
  margin-bottom: 3px;
}
.gp-cr-hash {
  font-family: var(--font-mono);
  font-size: var(--font-ui-smaller);
  font-weight: 600;
  color: var(--interactive-accent);
}
.gp-cr-date {
  margin-left: auto;
  font-size: 11px;
  color: var(--text-faint);
}
.gp-cr-msg {
  font-size: var(--font-ui-size);
  color: var(--text-normal);
  line-height: 1.4;
  word-break: break-word;
}

/* Diff 弹窗 */
.gp-diff-modal {
  width: min(860px, 92vw);
  height: min(680px, 86vh);
  display: flex;
  flex-direction: column;
  overflow: hidden;
}
.gp-diff-head {
  display: flex;
  align-items: center;
  justify-content: space-between;
  padding: 10px 14px;
  border-bottom: 1px solid var(--background-modifier-border);
}
.gp-diff-title {
  font-family: var(--font-mono);
  font-weight: 600;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}
.gp-diff-body {
  flex: 1;
  min-height: 0;
  overflow: hidden;
  display: flex;
  flex-direction: column;
  background: var(--background-primary);
}
.gp-diff-actions {
  display: flex;
  justify-content: flex-end;
  gap: 8px;
  padding: 10px 14px;
  border-top: 1px solid var(--background-modifier-border);
}

/* 三点脉冲 */
.gp-dots {
  display: inline-flex;
  gap: 3px;
  align-items: center;
}
.gp-dots i {
  width: 4px;
  height: 4px;
  border-radius: 50%;
  background: currentColor;
  animation: gp-pulse var(--anim-loop) infinite;
}
.gp-dots i:nth-child(2) {
  animation-delay: 0.16s;
}
.gp-dots i:nth-child(3) {
  animation-delay: 0.32s;
}
@keyframes gp-pulse {
  0%,
  60%,
  100% {
    opacity: 0.3;
    transform: translateY(0);
  }
  30% {
    opacity: 1;
    transform: translateY(-2px);
  }
}
@media (prefers-reduced-motion: reduce) {
  .gp-dots i {
    animation: none;
    opacity: 0.6;
  }
}

/* 按压反馈 */
.gp-tool-btn:active:not(:disabled),
.gp-kind-btn:active,
.gp-view-btn:active,
.gp-cmd-btn:active:not(:disabled),
.gp-mini-btn:active:not(:disabled),
.gp-batch-pill:active,
.gp-op-btn:active {
  transform: scale(0.96);
}
@media (hover: none) {
  .gp-tool-btn:active:not(:disabled),
  .gp-kind-btn:active,
  .gp-view-btn:active,
  .gp-cmd-btn:active:not(:disabled),
  .gp-mini-btn:active:not(:disabled),
  .gp-batch-pill:active,
  .gp-op-btn:active {
    transform: none;
  }
  .gp-row-ops {
    opacity: 1;
  }
}
</style>
