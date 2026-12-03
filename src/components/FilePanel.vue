<script setup lang="ts">
import { ref } from "vue";
import { invoke } from "@tauri-apps/api/core";
import { open as openDialog } from "@tauri-apps/plugin-dialog";

const props = defineProps<{
  rulesOpts: Record<string, unknown>;
  modelId: string;
  useGpu: boolean;
  busy: boolean;
}>();

const emit = defineEmits<{
  started: [];
  done: [result: unknown];
  error: [msg: string];
}>();

const filePath = ref("");
const dragOver = ref(false);

async function pickFile() {
  const picked = await openDialog({
    title: "انتخاب فایل صوتی یا تصویری",
    multiple: false,
    filters: [
      {
        name: "رسانه",
        extensions: [
          "wav", "mp3", "m4a", "flac", "ogg", "opus", "aac", "wma",
          "mp4", "mkv", "webm", "avi", "mov", "mpg", "mpeg",
        ],
      },
    ],
  });
  if (picked) filePath.value = picked as string;
}

async function onDrop(e: DragEvent) {
  dragOver.value = false;
  // روش ۱: مسیر کامل از WebKitPath (کروم/وب‌ویو)
  const files = e.dataTransfer?.files;
  if (files && files.length > 0) {
    const p = (files[0] as unknown as { path?: string }).path;
    if (p) {
      filePath.value = p;
      return;
    }
  }
  // روش ۲: در Tauri v2 مسیر از طریق text/plain (file:// URL) می‌آید
  const text = e.dataTransfer?.getData("text/plain");
  if (text) {
    const p = text.startsWith("file://") ? decodeURIComponent(text.replace(/^file:\/\//, "").replace(/\//g, "\\")) : text;
    if (p && /\.[a-z0-9]{2,5}$/i.test(p)) {
      filePath.value = p;
      return;
    }
  }
  // روش ۳: بدون مسیر — از دایالوگ سیستمی بخواه (مطمئن‌ترین راه)
  showToastFallback();
}

async function showToastFallback() {
  emit("error", "مسیر فایل رهاشده قابل خواندن نبود؛ حالا پنجرهٔ انتخاب فایل باز می‌شود…");
  await pickFile();
}

async function start() {
  if (!filePath.value) return;
  emit("started");
  try {
    const result = await invoke("cmd_transcribe_file", {
      path: filePath.value,
      opts: props.rulesOpts,
      modelId: props.modelId,
      useGpu: props.useGpu,
    });
    emit("done", result);
  } catch (e) {
    emit("error", String(e));
  }
}
</script>

<template>
  <div class="card">
    <h3>📁 ترانویسی فایل</h3>
    <p class="hint" style="margin-bottom: 14px">
      فایل صوتی یا تصویری (WAV، MP3، M4A، MP4، MKV، …) را انتخاب کنید.
      خروجی طبق شیوه‌نامهٔ GoTranscript فارسی پردازش می‌شود.
    </p>

    <div
      class="dropzone"
      :class="{ drag: dragOver }"
      @click="pickFile"
      @dragover.prevent="dragOver = true"
      @dragleave="dragOver = false"
      @drop.prevent="onDrop"
    >
      <div class="icon">🎧</div>
      <template v-if="filePath">
        <div style="font-weight: 600">{{ filePath.split(/[\\/]/).pop() }}</div>
        <div class="hint" style="font-size: 12px; margin-top: 4px; unicode-bidi: embed; direction: ltr">
          {{ filePath }}
        </div>
      </template>
      <template v-else>
        <div>فایل را اینجا رها کنید یا کلیک کنید</div>
        <div class="hint" style="margin-top: 4px; font-size: 12.5px">
          فرمت‌های صوتی و ویدیویی رایج
        </div>
      </template>
    </div>

    <div style="display: flex; gap: 10px; margin-top: 14px">
      <button class="btn" @click="pickFile"> انتخاب فایل…</button>
      <button class="btn primary" :disabled="!filePath || busy" @click="start">
        {{ busy ? "در حال پردازش…" : "▶ شروع ترانویسی" }}
      </button>
    </div>
  </div>
</template>
