<script setup lang="ts">
import { ref, onMounted, onUnmounted } from "vue";
import { invoke } from "@tauri-apps/api/core";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";

const props = defineProps<{
  rulesOpts: Record<string, unknown>;
  modelId: string;
  useGpu: boolean;
}>();

const emit = defineEmits<{
  transcript: [result: unknown];
  error: [msg: string];
}>();

const source = ref<"mic" | "system">("mic");
const recording = ref(false);
const liveTexts = ref<string[]>([]);
const elapsed = ref(0);
let timer: number | undefined;
let unlisteners: UnlistenFn[] = [];

onMounted(async () => {
  unlisteners.push(
    await listen<{ paragraphs: Array<{ text: string }> }>("live-transcript", (e) => {
      for (const p of e.payload.paragraphs) {
        liveTexts.value.push(p.text);
      }
    })
  );
  unlisteners.push(
    await listen<{ error: string }>("live-error", (e) => {
      emit("error", e.payload.error);
    })
  );
});

onUnmounted(() => {
  unlisteners.forEach((u) => u());
  if (timer) clearInterval(timer);
});

async function start() {
  liveTexts.value = [];
  elapsed.value = 0;
  try {
    await invoke("cmd_start_live", {
      source: source.value,
      opts: props.rulesOpts,
      modelId: props.modelId,
      useGpu: props.useGpu,
    });
    recording.value = true;
    timer = window.setInterval(() => (elapsed.value += 1), 1000);
  } catch (e) {
    emit("error", String(e));
  }
}

async function stop() {
  if (timer) clearInterval(timer);
  try {
    const result = await invoke("cmd_stop_live");
    recording.value = false;
    emit("transcript", result);
  } catch (e) {
    emit("error", String(e));
  }
}

function fmtElapsed(s: number): string {
  const m = Math.floor(s / 60);
  const sec = s % 60;
  return `${String(m).padStart(2, "0")}:${String(sec).padStart(2, "0")}`;
}
</script>

<template>
  <div class="card live-box">
    <h3>🎙️ ضبط و ترانویسی زنده</h3>
    <p class="hint">
      از میکروفون یا صدای در حال پخش در ویندوز (مثل مرورگر) به‌صورت زنده ترانویسی کنید.
      هر ۳۰ ثانیه، متن تشخیص‌داده‌شده به‌روزرسانی می‌شود.
    </p>

    <div class="live-controls">
      <div class="source-tabs">
        <button
          class="source-tab"
          :class="{ active: source === 'mic' }"
          :disabled="recording"
          @click="source = 'mic'"
        >
          🎤 میکروفون
        </button>
        <button
          class="source-tab"
          :class="{ active: source === 'system' }"
          :disabled="recording"
          @click="source = 'system'"
        >
          🔊 صدای سیستم
        </button>
      </div>

      <button v-if="!recording" class="btn primary" @click="start">
        ● شروع ضبط
      </button>
      <template v-else>
        <span style="display: flex; align-items: center; gap: 8px">
          <span class="rec-dot"></span>
          <span style="font-variant-numeric: tabular-nums">{{ fmtElapsed(elapsed) }}</span>
        </span>
        <button class="btn danger" @click="stop">■ توقف و دریافت متن</button>
      </template>
    </div>

    <div v-if="liveTexts.length" class="transcript" style="min-height: 120px; max-height: 300px">
      <p v-for="(t, i) in liveTexts" :key="i">{{ t }}</p>
    </div>
    <p v-else-if="recording" class="hint" style="text-align: center; padding: 20px">
      در حال شنیدن… (اولین متن پس از ~۳۵ ثانیه ظاهر می‌شود)
    </p>
  </div>
</template>
