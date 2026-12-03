<script setup lang="ts">
import { ref } from "vue";
import { invoke } from "@tauri-apps/api/core";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import { onMounted, onUnmounted } from "vue";
import { open as openDialog } from "@tauri-apps/plugin-dialog";

interface ModelInfo {
  id: string;
  label: string;
  sizeMb: number;
  desc: string;
  downloaded: boolean;
}

interface PartInfo {
  downloadedMb: number;
  totalMb: number;
  percent: number;
}

const props = defineProps<{ models: ModelInfo[] }>();
const emit = defineEmits<{
  refresh: [];
  error: [msg: string];
  toast: [msg: string];
}>();

interface DlState {
  percent: number;
  paused: boolean;
  downloadedMb: number;
  totalMb: number;
}
const downloading = ref<Record<string, DlState>>({});
const partInfo = ref<Record<string, PartInfo>>({});
let unlisteners: UnlistenFn[] = [];

onMounted(async () => {
  unlisteners.push(
    await listen<{
      model: string;
      downloadedMb: number;
      totalMb: number;
      percent: number;
      paused?: boolean;
      done?: boolean;
    }>("model-download-progress", (e) => {
      const p = e.payload;
      if (p.done || p.percent >= 100) {
        delete downloading.value[p.model];
        emit("refresh");
        emit("toast", `مدل ${p.model} دانلود شد`);
      } else {
        downloading.value[p.model] = {
          percent: p.percent,
          paused: p.paused ?? false,
          downloadedMb: p.downloadedMb ?? 0,
          totalMb: p.totalMb ?? 0,
        };
      }
    })
  );
  unlisteners.push(
    await listen<{ model: string }>("model-download-cancelled", (e) => {
      delete downloading.value[e.payload.model];
      emit("toast", "دانلود لغو شد — از همان‌جا قابل ادامه است");
      loadPartInfo();
    })
  );
  loadPartInfo();
});

async function loadPartInfo() {
  for (const m of props.models) {
    if (m.downloaded) continue;
    try {
      const info = await invoke<PartInfo | null>("model_part_info", { modelId: m.id });
      if (info) partInfo.value[m.id] = info;
    } catch { /* ignore */ }
  }
}

onUnmounted(() => unlisteners.forEach((u) => u()));

async function download(id: string) {
  try {
    await invoke("cmd_download_model", { modelId: id });
  } catch (e) {
    emit("error", "دانلود شکست خورد: " + String(e));
    loadPartInfo();
  }
}

async function pauseOrResume(id: string) {
  try {
    await invoke("pause_download", { modelId: id });
  } catch (e) {
    emit("error", String(e));
  }
}

async function cancel(id: string) {
  try {
    await invoke("cancel_download", { modelId: id });
  } catch (e) {
    emit("error", String(e));
  }
}

async function importFile(id: string) {
  const picked = await openDialog({
    title: "انتخاب فایل مدل (ggml-*.bin)",
    multiple: false,
    filters: [{ name: "مدل Whisper GGML", extensions: ["bin"] }],
  });
  if (!picked) return;
  try {
    const r = await invoke<{ sizeMb: number }>("import_model", {
      modelId: id,
      srcPath: picked as string,
    });
    emit("refresh");
    emit("toast", `مدل ${id} ایمپورت شد (${r.sizeMb} مگابایت)`);
  } catch (e) {
    emit("error", "ایمپورت شکست خورد: " + String(e));
  }
}

function fmtSize(mb: number): string {
  return mb >= 1000 ? (mb / 1000).toFixed(1) + " گیگابایت" : mb + " مگابایت";
}
</script>

<template>
  <div class="card">
    <h3>🧠 مدل‌های تشخیص گفتار (Whisper)</h3>
    <p class="hint" style="margin-bottom: 10px">
      مدل‌ها یک بار دانلود و روی سیستم ذخیره می‌شوند؛ ترانویسی کاملاً آفلاین است.
      دانلود ۴ کانکشن موازی دارد، قابل توقف/ادامه است و بعد از قطعی از همان‌جا ادامه می‌یابد.
    </p>
    <p class="hint" style="margin-bottom: 14px">
      💡 مدل <strong>فارسی تیون‌شده</strong> روی ~۲۴۰ ساعت گفتار فارسی آموزش دیده و برای فارسی
      دقیق‌تر از مدل‌های عمومی است. اگر دانلود مستقیم با مشکل روبرو شد، فایل
      <span dir="ltr">ggml-*.bin</span> را جداگانه دانلود و با دکمهٔ «ایمپورت» انتخاب کنید.
    </p>

    <div v-for="m in models" :key="m.id" class="model-item">
      <div class="info">
        <div class="name">{{ m.label }}</div>
        <div class="meta">{{ m.desc }} — حدود {{ fmtSize(m.sizeMb) }}</div>

        <div v-if="downloading[m.id]" class="progress-track" style="margin: 8px 0 0">
          <div
            class="progress-fill"
            :style="{ width: downloading[m.id].percent + '%' }"
            :class="{ paused: downloading[m.id].paused }"
          ></div>
        </div>
        <div v-if="downloading[m.id]" class="hint" style="font-size: 11.5px; margin-top: 3px">
          {{ downloading[m.id].percent }}٪
          ({{ downloading[m.id].downloadedMb }} از {{ downloading[m.id].totalMb }} مگابایت)
          {{ downloading[m.id].paused ? " — متوقف شده" : "" }}
        </div>

        <div v-else-if="partInfo[m.id] && !m.downloaded" class="hint" style="font-size: 11.5px; margin-top: 4px">
          ⏸ دانلود نیمه‌کاره: {{ partInfo[m.id].percent }}٪ ({{ partInfo[m.id].downloadedMb }} از
          {{ partInfo[m.id].totalMb }} مگابایت) — «ادامهٔ دانلود» از همان‌جا ادامه می‌دهد
        </div>
      </div>

      <span v-if="m.downloaded" class="badge ok">دانلود شده ✓</span>
      <span v-else-if="downloading[m.id]" class="badge dl">
        {{ Math.round(downloading[m.id].percent) }}٪
      </span>

      <div style="display: flex; gap: 6px; flex-wrap: wrap">
        <button
          v-if="!m.downloaded && downloading[m.id] === undefined"
          class="btn small"
          @click="download(m.id)"
        >
          {{ partInfo[m.id] ? "▶ ادامهٔ دانلود" : "⬇ دانلود" }}
        </button>

        <template v-if="downloading[m.id]">
          <button class="btn small" @click="pauseOrResume(m.id)">
            {{ downloading[m.id].paused ? "▶ ادامه" : "⏸ توقف" }}
          </button>
          <button class="btn small danger" @click="cancel(m.id)">✖ لغو</button>
        </template>

        <button
          v-if="!m.downloaded && downloading[m.id] === undefined"
          class="btn small"
          @click="importFile(m.id)"
          title="دانلود دستی فایل ggml و انتخاب آن از دیسک"
        >
          📂 ایمپورت فایل
        </button>

        <button v-if="m.downloaded" class="btn small" @click="remove(m.id)">🗑 حذف</button>
      </div>
    </div>

    <div style="margin-top: 14px; display: flex; gap: 8px">
      <button class="btn small" @click="openDir">📁 باز کردن پوشهٔ مدل‌ها</button>
    </div>
  </div>
</template>

<script lang="ts">
import { invoke } from "@tauri-apps/api/core";
export default {
  name: "ModelsPanel",
  methods: {
    async remove(id: string) {
      try {
        await invoke("delete_model", { modelId: id });
        this.$emit("refresh");
        this.$emit("toast", `مدل ${id} حذف شد`);
      } catch (e) {
        this.$emit("error", "حذف شکست خورد: " + String(e));
      }
    },
    async openDir() {
      try {
        await invoke("open_models_dir");
      } catch (e) {
        this.$emit("error", String(e));
      }
    },
  },
};
</script>
