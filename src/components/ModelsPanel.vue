<script setup lang="ts">
import { ref } from "vue";
import { invoke } from "@tauri-apps/api/core";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import { onMounted, onUnmounted } from "vue";

interface ModelInfo {
  id: string;
  label: string;
  sizeMb: number;
  desc: string;
  downloaded: boolean;
}

const props = defineProps<{ models: ModelInfo[] }>();
const emit = defineEmits<{
  refresh: [];
  error: [msg: string];
  toast: [msg: string];
}>();

const downloading = ref<Record<string, number>>({});
let unlisteners: UnlistenFn[] = [];

onMounted(async () => {
  unlisteners.push(
    await listen<{
      model: string;
      downloadedMb: number;
      totalMb: number;
      percent: number;
    }>("model-download-progress", (e) => {
      const p = e.payload;
      if (p.percent >= 100) {
        delete downloading.value[p.model];
        emit("refresh");
        emit("toast", `مدل ${p.model} دانلود شد`);
      } else {
        downloading.value[p.model] = p.percent;
      }
    })
  );
});

onUnmounted(() => unlisteners.forEach((u) => u()));

async function download(id: string) {
  try {
    await invoke("cmd_download_model", { modelId: id });
  } catch (e) {
    emit("error", "دانلود شکست خورد: " + String(e));
  }
}

async function remove(id: string) {
  try {
    await invoke("delete_model", { modelId: id });
    emit("refresh");
    emit("toast", `مدل ${id} حذف شد`);
  } catch (e) {
    emit("error", "حذف شکست خورد: " + String(e));
  }
}
</script>

<template>
  <div class="card">
    <h3>🧠 مدل‌های تشخیص گفتار (Whisper)</h3>
    <p class="hint" style="margin-bottom: 14px">
      مدل‌ها یک بار دانلود و روی سیستم ذخیره می‌شوند؛ ترانویسی کاملاً آفلاین انجام می‌شود.
      برای فارسی، large-v3 بیشترین دقت را دارد و large-v3-turbo تعادل سرعت/دقت.
    </p>

    <div v-for="m in models" :key="m.id" class="model-item">
      <div class="info">
        <div class="name">{{ m.label }}</div>
        <div class="meta">{{ m.desc }} — حدود {{ m.sizeMb >= 1000 ? (m.sizeMb / 1000).toFixed(1) + ' گیگابایت' : m.sizeMb + ' مگابایت' }}</div>
        <div v-if="downloading[m.id] !== undefined" class="progress-track" style="margin: 8px 0 0">
          <div class="progress-fill" :style="{ width: downloading[m.id] + '%' }"></div>
        </div>
      </div>

      <span v-if="m.downloaded" class="badge ok">دانلود شده ✓</span>
      <span v-else-if="downloading[m.id] !== undefined" class="badge dl">
        {{ Math.round(downloading[m.id]) }}٪
      </span>

      <button
        v-if="!m.downloaded && downloading[m.id] === undefined"
        class="btn small"
        @click="download(m.id)"
      >
        ⬇ دانلود
      </button>
      <button v-if="m.downloaded" class="btn small" @click="remove(m.id)">🗑 حذف</button>
    </div>
  </div>
</template>
