import { test } from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { createRequire } from "node:module";
import { runInNewContext } from "node:vm";
import ts from "typescript";

const nativeRequire = createRequire(import.meta.url);
function loadTypescript(path, mocks) {
  const source = readFileSync(new URL(path, import.meta.url), "utf8");
  const js = ts.transpileModule(source, {
    compilerOptions: { module: ts.ModuleKind.CommonJS, target: ts.ScriptTarget.ES2020 },
  }).outputText;
  const module = { exports: {} };
  const require = (name) => name in mocks ? mocks[name] : nativeRequire(name);
  runInNewContext(`(function(require,module,exports){${js}\n})`, { console, setTimeout, clearTimeout })(
    require, module, module.exports,
  );
  return module.exports;
}

test("相同配置编号在不同项目中不会指向同一个运行进程", () => {
  const { runConfigActionKey } = loadTypescript("../src/stores/runConfigs.ts", {
    pinia: { defineStore: () => () => ({}) },
    "../ipc/tauri": {},
    "./console": {},
    "./ui": {},
    "./vault": {},
  });
  assert.notEqual(runConfigActionKey("shared-id", "D:/projects/a"), runConfigActionKey("shared-id", "D:/projects/b"));
  assert.equal(runConfigActionKey("id", "D:\\projects\\a\\"), runConfigActionKey("id", "D:/projects/a"));
});

test("切换项目后，旧项目编译完成不会停止或重启原进程", async () => {
  let finishBuild;
  let startedBuild;
  const buildStarted = new Promise((resolve) => { startedBuild = resolve; });
  const buildFinished = new Promise((resolve) => { finishBuild = resolve; });
  const stopped = [];
  const spawned = [];
  const consoleStore = {
    runs: [{ id: 1, command: "mvn tomcat7:run" }],
    trackSpawned() {},
    waitExit: () => buildFinished,
    stop: (id) => stopped.push(id),
    spawn: async (...args) => { spawned.push(args); return { id: 3 }; },
  };
  const { drainAndRebuild } = loadTypescript("../src/lib/hotReloadRunner.ts", {
    "../ipc/tauri": { api: {
      runConfigsScanModules: async () => [{ rel_path: "app" }],
      buildGoalRun: async () => { startedBuild(); return { id: 2, command: "mvn compile", pid: 22 }; },
    } },
    "../stores/console": { useConsoleStore: () => consoleStore },
    "../stores/ui": { useUiStore: () => ({ notify() {} }) },
  });
  const store = {
    generation: 0, compiling: false, lastBuildOk: null, lastBuildMsg: "",
    _managed: { 1: { module: "app", command: "mvn tomcat7:run", jrebel: true } },
    _pendingFiles: new Set(["app/src/Main.java"]),
    _schedule() {}, watch() {}, unwatch() {},
  };
  const task = drainAndRebuild(store);
  await buildStarted;
  store.generation++;
  store._managed = {};
  finishBuild({ code: 0 });
  await task;
  assert.deepEqual(stopped, []);
  assert.deepEqual(spawned, []);
});
