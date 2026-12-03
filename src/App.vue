<script setup lang="ts">
import { ref, computed, onMounted, onUnmounted } from "vue";
import { invoke } from "@tauri-apps/api/core";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import { open, save } from "@tauri-apps/plugin-dialog";
import FilePanel from "./components/FilePanel.vue";
import LivePanel from "./components/LivePanel.vue";
import ModelsPanel from "./components/ModelsPanel.vue";
import SettingsPanel from "./components/SettingsPanel.vue";

// ─── State ───
type Tab = "file" | "live" | "models" | "settings";
const tab = ref<Tab>("file");

export interface RulesOptions {
  style: "CleanVerbatim" | "FullVerbatim";
  timestamps: "None" | "Every10Sec" | "Every30Sec" | "Every2Min" | "OnSpeakerChange";
  speaker_labels: boolean;
  default_speaker: string;
  sound_tags: boolean;
  zwnj: true;
  numbers: boolean;
  ezafe: boolean;
  no_exclamation: boolean;
  fix_guillemets: boolean;
  percentages: boolean;
  paragraphing: boolean;
  paragraph_max_chars: number;
}

const rulesOpts = ref<RulesOptions>({
  style: "CleanVerbatim",
  timestamps: "None",
  speaker_labels: true,
  default_speaker: "گوینده",
  sound_tags: true,
  zwnj: true,
  numbers: true,
  ezafe: true,
  no_exclamation: true,
  fix_guillemets: true,
  percentages: true,
  paragraphing: true,
  paragraph_max_chars: 500,
});

const selectedModel = ref("large-v3");
const useGpu = ref((localStorage.getItem("farsiscribe:useGpu") ?? "true") === "true");
function onGpuChange(v: boolean) {
  useGpu.value = v;
}

// ─── Models ───
interface ModelInfo {
  id: string;
  label: string;
  sizeMb: number;
  desc: string;
  downloaded: boolean;
}
const models = ref<ModelInfo[]>([]);

async function refreshModels() {
  try {
    models.value = await invoke<ModelInfo[]>("list_models");
  } catch (e) {
    showToast("خطا در فهرست مدل‌ها: " + e, true);
  }
}

// مدل پیش‌فرض: اولین مدل دانلودشده یا large-v3
onMounted(async () => {
  await refreshModels();
  const dl = models.value.find((m) => m.downloaded);
  if (dl) selectedModel.value = dl.id;
  const saved = localStorage.getItem("farsiscribe:model");
  if (saved && models.value.some((m) => m.id === saved)) selectedModel.value = saved;
});

function onModelChange(id: string) {
  selectedModel.value = id;
  localStorage.setItem("farsiscribe:model", id);
}

// ─── Toast ───
const toast = ref<{ msg: string; err: boolean } | null>(null);
let toastTimer: number | undefined;

function showToast(msg: string, err = false) {
  toast.value = { msg, err };
  if (toastTimer) clearTimeout(toastTimer);
  toastTimer = window.setTimeout(() => (toast.value = null), 3500);
}

// ─── Transcript (shared between panels) ───
export interface Paragraph {
  text: string;
  start_ms: number;
  end_ms: number;
}
export interface SrtEntry {
  index: number;
  start_ms: number;
  end_ms: number;
  text: string;
}
export interface TranscriptResult {
  paragraphs: Paragraph[];
  segments: SrtEntry[];
  stats: {
    segments_in: number;
    paragraphs_out: number;
    srt_entries: number;
    repetitions_removed: number;
    fillers_removed: number;
    zwnj_fixed: number;
    numbers_converted: number;
    duration_ms: number;
  };
}

const transcript = ref<TranscriptResult | null>(null);
const busy = ref(false);
const progress = ref<{ stage: string; percent: number } | null>(null);
const progressLabel = computed(() => {
  const s = progress.value?.stage ?? "";
  const map: Record<string, string> = {
    loading: "بارگذاری مدل…",
    loaded: "مدل بارگذاری شد",
    decoding: "دیکود فایل صوتی…",
    transcribing: "در حال تشخیص گفتار…",
    rules: "اعمال قوانین GoTranscript…",
    done: "تمام شد",
  };
  return map[s] ?? s;
});

let unlisteners: UnlistenFn[] = [];

onMounted(async () => {
  unlisteners.push(
    await listen<{ stage: string; percent: number }>("transcribe-progress", (e) => {
      progress.value = e.payload;
      if (e.payload.stage === "done") {
        setTimeout(() => (progress.value = null), 800);
      }
    })
  );
});

onUnmounted(() => {
  unlisteners.forEach((u) => u());
});

// ─── Save ───
async function saveTxt() {
  if (!transcript.value) return;
  const path = await save({
    title: "ذخیرهٔ متن",
    defaultPath: "transcript.txt",
    filters: [{ name: "Text", extensions: ["txt"] }],
  });
  if (!path) return;
  try {
    const n = await invoke<number>("cmd_save_txt", { path });
    showToast(`${n} پاراگراف ذخیره شد`);
  } catch (e) {
    showToast("ذخیره شکست خورد: " + e, true);
  }
}

async function saveSrt() {
  if (!transcript.value) return;
  const path = await save({
    title: "ذخیرهٔ زیرنویس",
    defaultPath: "transcript.srt",
    filters: [{ name: "SubRip", extensions: ["srt"] }],
  });
  if (!path) return;
  try {
    const n = await invoke<number>("cmd_save_srt", { path });
    showToast(`${n} قطعهٔ زیرنویس ذخیره شد`);
  } catch (e) {
    showToast("ذخیره شکست خورد: " + e, true);
  }
}

async function copyAll() {
  if (!transcript.value) return;
  const text = transcript.value.paragraphs.map((p) => p.text).join("\n\n");
  await navigator.clipboard.writeText(text);
  showToast("متن در کلیپ‌بورد کپی شد");
}

// فرمت زمان قابل نمایش
function fmtDuration(ms: number): string {
  const s = Math.round(ms / 1000);
  const m = Math.floor(s / 60);
  const h = Math.floor(m / 60);
  if (h > 0) return `${h} ساعت و ${m % 60} دقیقه`;
  if (m > 0) return `${m} دقیقه و ${s % 60} ثانیه`;
  return `${s} ثانیه`;
}
</script>

<template>
  <div class="app-shell">
    <header class="topbar">
      <div class="brand">
        <div class="logo">✍️</div>
        <span>فارسی‌اسکرایب</span>
        <span class="hint" style="font-size: 12px">تبدیل گفتار فارسی به متن</span>
      </div>
      <div class="actions">
        <button class="btn small" @click="saveTxt" :disabled="!transcript">💾 TXT</button>
        <button class="btn small" @click="saveSrt" :disabled="!transcript || transcript.segments.length === 0">🎬 SRT</button>
        <button class="btn small" @click="copyAll" :disabled="!transcript">📋 کپی</button>
      </div>
    </header>

    <div class="main-area">
      <aside class="sidebar">
        <button class="tab-btn" :class="{ active: tab === 'file' }" @click="tab = 'file'">
          <span class="icon">📁</span> فایل صوتی/تصویری
        </button>
        <button class="tab-btn" :class="{ active: tab === 'live' }" @click="tab = 'live'">
          <span class="icon">🎙️</span> ضبط زنده
        </button>
        <button class="tab-btn" :class="{ active: tab === 'models' }" @click="tab = 'models'">
          <span class="icon">🧠</span> مدل‌ها
        </button>
        <button class="tab-btn" :class="{ active: tab === 'settings' }" @click="tab = 'settings'">
          <span class="icon">⚙️</span> قوانین و تنظیمات
        </button>

        <div class="card" style="margin-top: 14px">
          <h3 style="font-size: 13px">مدل فعال</h3>
          <select v-model="selectedModel" @change="onModelChange(selectedModel)">
            <option v-for="m in models" :key="m.id" :value="m.id">
              {{ m.label }}{{ m.downloaded ? " ✓" : "" }}
            </option>
          </select>
          <p class="hint" style="margin-top: 8px; font-size: 12px">
            {{ models.find((m) => m.id === selectedModel)?.desc }}
          </p>
        </div>

        <div v-if="progress" class="card" style="margin-top: 14px">
          <div style="font-size: 12.5px">{{ progressLabel }}</div>
          <div class="progress-track">
            <div class="progress-fill" :style="{ width: progress.percent + '%' }"></div>
          </div>
          <div class="hint" style="font-size: 11.5px">{{ progress.percent }}٪</div>
        </div>

        <div v-if="transcript" class="card" style="margin-top: 14px">
          <h3 style="font-size: 13px">آمار پردازش</h3>
          <div class="hint" style="font-size: 12px; line-height: 2">
            مدت صدا: {{ fmtDuration(transcript.stats.duration_ms) }}<br />
            قطعات: {{ transcript.stats.segments_in }}<br />
            پاراگراف‌ها: {{ transcript.stats.paragraphs_out }}<br />
            اصلاح نیم‌فاصله: {{ transcript.stats.zwnj_fixed }} قطعه<br />
            اعداد تبدیل‌شده: {{ transcript.stats.numbers_converted }}
          </div>
        </div>
      </aside>

      <main class="content">
        <FilePanel
          v-if="tab === 'file'"
          :rules-opts="rulesOpts"
          :model-id="selectedModel"
          :use-gpu="useGpu"
          :busy="busy"
          @started="busy = true"
          @done="(r) => {
            transcript = r;
            busy = false;
          }"
          @error="(e) => {
            busy = false;
            showToast(e, true);
          }"
        />

        <LivePanel
          v-if="tab === 'live'"
          :rules-opts="rulesOpts"
          :model-id="selectedModel"
          :use-gpu="useGpu"
          @transcript="(r) => (transcript = r)"
          @error="(e) => showToast(e, true)"
        />

        <ModelsPanel
          v-if="tab === 'models'"
          :models="models"
          @refresh="refreshModels"
          @error="(e) => showToast(e, true)"
          @toast="(m) => showToast(m)"
        />

        <SettingsPanel v-if="tab === 'settings'" v-model:opts="rulesOpts" @gpu-change="onGpuChange" />

        <!-- نمایش متن -->
        <div v-if="transcript" class="card" style="margin-top: 4px">
          <h3>📝 متن ترانویسی</h3>
          <div class="transcript" dir="rtl">
            <p v-for="(p, i) in transcript.paragraphs" :key="i" v-html="renderParagraph(p.text)"></p>
            <p
              v-if="transcript.paragraphs.length === 0"
              class="empty"
            >
              متنی تشخیص داده نشد.
            </p>
          </div>
        </div>
      </main>
    </div>

    <footer class="statusbar">
      <div class="engine-status">
        <span class="dot" :class="{ on: !!transcript }"></span>
        {{ transcript ? "آفلاین Whisper" : "آماده" }}
      </div>
      <span>|</span>
      <span>شیوه‌نامه: GoTranscript فارسی</span>
      <span>|</span>
      <span>مدل: {{ selectedModel }}</span>
      <span>|</span>
      <span>پردازش: {{ useGpu ? "GPU" : "CPU" }}</span>
      <span style="flex: 1"></span>
      <span>FarsiScribe v0.1</span>
    </footer>

    <div v-if="toast" class="toast" :class="{ err: toast.err }">{{ toast.msg }}</div>
  </div>
</template>

<script lang="ts">
// رندر پاراگراف: زمان‌نما [00:00:10] و برچسب گوینده «نام:» رنگی می‌شوند
function renderParagraph(text: string): string {
  const esc = text
    .replace(/&/g, "&amp;")
    .replace(/</g, "&lt;")
    .replace(/>/g, "&gt;");
  return esc
    .replace(/\[(\d{2}:\d{2}:\d{2})\]/g, '<span class="ts-tag">[$1]</span>')
    .replace(/^([^:\s\[]{2,20}):/u, '<span class="speaker">$1:</span>');
}
export default { name: "App", methods: { renderParagraph } };
</script>
