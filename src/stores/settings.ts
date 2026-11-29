import { defineStore } from "pinia";
import { api } from "../ipc/tauri";
import { defaultSettings, type MotionLevel } from "../types";
import { setLang } from "../i18n";

/** 轻量查询代码配色明暗归属（避免首屏静态拉入整套 editorThemes 色板与语法高亮表） */
function codeThemeModeOf(pref: string): "dark" | "light" | null {
  if (pref === "paper" || pref === "warm") return "light";
  if (pref === "deep" || pref === "midnight" || pref === "contrast") return "dark";
  return null;
}

export const useSettingsStore = defineStore("settings", {
  state: () => ({
    loaded: false,
    data: defaultSettings(),
    configDir: "",
    snippetsDir: "",
  }),
  actions: {
    async init() {
      if (this.loaded) return;
      try {
        this.data = { ...defaultSettings(), ...(await api.getSettings()) };
      } catch {
        this.data = defaultSettings();
      }
      try {
        const dirs = await api.getConfigDirs();
        this.configDir = dirs.config_dir;
        this.snippetsDir = dirs.snippets_dir;
      } catch {
        /* 忽略 */
      }
      // 修正历史残留的「亮色界面 + 暗色代码主题」（如 contrast 黑底）割裂状态
      const codeMode = codeThemeModeOf(this.data.code_theme);
      const healed = !!(codeMode && codeMode !== (this.data.theme === "light" ? "light" : "dark"));
      if (healed) {
        this.data.code_theme = "auto";
      }
      this.loaded = true;
      this.applyTheme();
      setLang(this.data.language === "en" ? "en" : "zh");
      this.applyFontScale();
      this.applyMotionLevel();
      if (healed) void this.persist();
    },
    async persist() {
      await api.saveSettings(this.data);
    },
    setTheme(theme: "dark" | "light") {
      this.data.theme = theme;
      // 切换界面明暗时，若原手选代码配色明暗相反则自动归回跟随界面，杜绝切换后编辑区仍为黑色/白色
      const codeMode = codeThemeModeOf(this.data.code_theme);
      if (codeMode && codeMode !== theme) {
        this.data.code_theme = "auto";
      }
      this.applyTheme();
      void this.persist();
    },
    /** 代码配色主题（"auto" 跟随界面；手选深/浅代码配色时同步界面明暗，保持全站视觉统一） */
    setCodeTheme(key: string) {
      this.data.code_theme = key;
      const codeMode = codeThemeModeOf(key);
      if (codeMode && codeMode !== this.data.theme) {
        this.data.theme = codeMode;
        this.applyTheme();
      }
      void this.persist();
    },
    toggleTheme() {
      this.setTheme(this.data.theme === "dark" ? "light" : "dark");
    },
    setLanguage(lang: "zh" | "en") {
      this.data.language = lang;
      setLang(lang);
      this.persist();
    },
    applyFontScale() {
      const map: Record<string, number> = { xs: 0.9, sm: 0.96, md: 1.04, lg: 1.12, xl: 1.22 };
      const scale = map[this.data.font_scale] || 1;
      document.documentElement.style.setProperty("--font-scale", String(scale));
    },
    setFontScale(scale: string) {
      this.data.font_scale = scale;
      this.applyFontScale();
      this.persist();
    },
    /** 动效强度：挂 data-motion 到 <html>，与系统 prefers-reduced-motion 双保险 */
    applyMotionLevel() {
      const lv = this.data.motion_level === "off" || this.data.motion_level === "reduced"
        ? this.data.motion_level
        : "full";
      document.documentElement.setAttribute("data-motion", lv);
    },
    setMotionLevel(level: MotionLevel) {
      this.data.motion_level = level;
      this.applyMotionLevel();
      this.persist();
    },
    applyTheme() {
      // 直接切换根属性走纯 CSS 变量重绘（<4ms），避免 startViewTransition 在大文件树/编辑器下截取全屏位图造成卡顿
      const next = this.data.theme === "light" ? "light" : "dark";
      document.documentElement.dataset.theme = next;
      document.documentElement.style.colorScheme = next;
    },
  },
});
