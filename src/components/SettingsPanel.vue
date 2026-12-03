<script setup lang="ts">
import { ref, watch, computed, onMounted } from "vue";
import { invoke } from "@tauri-apps/api/core";

const opts = defineModel<{ opts: Record<string, unknown> }>("opts");

// ── سخت‌افزار ──
interface GpuInfo {
  gpuBackend: string;
  gpuName: string;
  hasGpuBuild: boolean;
  cpuCores: number;
}
const gpu = ref<GpuInfo | null>(null);
const useGpu = ref<boolean>(
  (localStorage.getItem("farsiscribe:useGpu") ?? "true") === "true"
);

onMounted(async () => {
  try {
    gpu.value = await invoke<GpuInfo>("cmd_gpu_info");
  } catch {
    gpu.value = { gpuBackend: "cpu", gpuName: "", hasGpuBuild: false, cpuCores: 1 };
  }
  emitGpu();
});

watch(useGpu, () => {
  localStorage.setItem("farsiscribe:useGpu", String(useGpu.value));
  emitGpu();
});

const emit = defineEmits<{ "gpu-change": [useGpu: boolean] }>();
function emitGpu() {
  emit("gpu-change", useGpu.value);
}

const backendLabel = computed(() => {
  switch (gpu.value?.gpuBackend) {
    case "cuda": return "CUDA (nVidia)";
    case "vulkan": return "Vulkan";
    default: return "CPU";
  }
});

const gpuAvailable = computed(
  () => !!gpu.value?.hasGpuBuild && !!gpu.value?.gpuName
);

// ── قوانین ──
const previewIn = ref("سلام! امروز 3 نفر اومدن و بزرگتر از 25 درصد کتابها رو میبینن");
const previewOut = ref("");

async function runPreview() {
  try {
    previewOut.value = await invoke<string>("cmd_preview_rules", {
      text: previewIn.value,
      opts: opts.value.opts,
    });
  } catch (e) {
    previewOut.value = "خطا: " + String(e);
  }
}

watch(
  () => opts.value.opts,
  () => runPreview(),
  { deep: true }
);

runPreview();
</script>

<template>
  <div class="card">
    <h3>🖥️ پردازنده و کارت گرافیک</h3>
    <p class="hint" style="margin-bottom: 14px">
      انتخاب دستگاه پردازش برای تشخیص گفتار. GPU سرعت را چند برابر می‌کند؛
      CPU روی همهٔ سیستم‌ها کار می‌کند.
    </p>

    <div class="hw-box">
      <div class="hw-row">
        <span class="lbl">کارت گرافیک شناسایی‌شده</span>
        <strong>{{ gpu?.gpuName || "…" }}</strong>
      </div>
      <div class="hw-row">
        <span class="lbl">موتور این نسخه</span>
        <strong>{{ backendLabel }}</strong>
        <span v-if="!gpu?.hasGpuBuild" class="hint" style="margin-inline-start: 6px">
          (نسخهٔ CPU — برای GPU نسخهٔ CUDA را نصب کنید)
        </span>
      </div>
      <div class="hw-row">
        <span class="lbl">هسته‌های CPU</span>
        <strong>{{ gpu?.cpuCores ?? "…" }}</strong>
      </div>

      <div class="switch-row" style="margin-top: 10px">
        <span class="lbl">استفاده از GPU<small v-if="gpuAvailable">وقتی فعال باشد، تشخیص با کارت گرافیک انجام می‌شود</small><small v-else>در این نسخه/سیستم GPU در دسترس نیست — روی CPU اجرا می‌شود</small></span>
        <label class="switch">
          <input type="checkbox" v-model="useGpu" :disabled="!gpuAvailable" />
          <span class="slider"></span>
        </label>
      </div>
    </div>
  </div>

  <div class="card" style="margin-top: 14px">
    <h3>⚙️ قوانین ترانویسی (شیوه‌نامهٔ GoTranscript)</h3>
    <p class="hint" style="margin-bottom: 16px">
      این گزینه‌ها نحوهٔ اعمال قوانین GoTranscript فارسی روی خروجی را کنترل می‌کنند.
      تغییرات روی ترانویسی بعدی اعمال می‌شود.
    </p>

    <div class="rules-grid">
      <div class="field">
        <label>نوع ترانویسی</label>
        <select v-model="opts.opts.style">
          <option value="CleanVerbatim">تروتمیز (حذف تکرارها و تکیه‌کلام‌ها)</option>
          <option value="FullVerbatim">تمام‌وکمال (همه‌چیز ثبت می‌شود)</option>
        </select>
      </div>

      <div class="field">
        <label>زمان‌نما</label>
        <select v-model="opts.opts.timestamps">
          <option value="None">بدون زمان‌نما</option>
          <option value="Every10Sec">هر ۱۰ ثانیه</option>
          <option value="Every30Sec">هر ۳۰ ثانیه</option>
          <option value="Every2Min">هر ۲ دقیقه</option>
          <option value="OnSpeakerChange">موقع تغییر گوینده</option>
        </select>
      </div>

      <div class="field">
        <label>برچسب گویندهٔ پیش‌فرض</label>
        <input type="text" v-model="opts.opts.default_speaker" placeholder="گوینده" />
      </div>

      <div class="field">
        <label>حداکثر نویسهٔ پاراگراف (قاعدهٔ ۵۰۰)</label>
        <input
          type="text"
          v-model="opts.opts.paragraph_max_chars"
          @input="(e) => (opts.opts.paragraph_max_chars = parseInt((e.target as HTMLInputElement).value) || 500)"
        />
      </div>

      <div class="switch-row">
        <span class="lbl">برچسب گوینده<small>«گوینده:» اول هر پاراگراف (قاعدهٔ ۹)</small></span>
        <label class="switch">
          <input type="checkbox" v-model="opts.opts.speaker_labels" />
          <span class="slider"></span>
        </label>
      </div>

      <div class="switch-row">
        <span class="lbl">نیم‌فاصله<small>می‌شود، کتاب‌ها، بزرگ‌تر (قواعد نیم‌فاصله)</small></span>
        <label class="switch">
          <input type="checkbox" v-model="opts.opts.zwnj" />
          <span class="slider"></span>
        </label>
      </div>

      <div class="switch-row">
        <span class="lbl">عددنویسی<small>کمتر از ۱۰ حروف؛ درصد با ٪ (قاعدهٔ ۱۶)</small></span>
        <label class="switch">
          <input type="checkbox" v-model="opts.opts.numbers" />
          <span class="slider"></span>
        </label>
      </div>

      <div class="switch-row">
        <span class="lbl">واج میانجی «ه‌ی»<small>خانه‌ی من (به‌جای خانه من)</small></span>
        <label class="switch">
          <input type="checkbox" v-model="opts.opts.ezafe" />
          <span class="slider"></span>
        </label>
      </div>

      <div class="switch-row">
        <span class="lbl">بدون علامت تعجب<small>قاعدهٔ ۸: هیچ‌جا علامت تعجب نمی‌آید</small></span>
        <label class="switch">
          <input type="checkbox" v-model="opts.opts.no_exclamation" />
          <span class="slider"></span>
        </label>
      </div>

      <div class="switch-row">
        <span class="lbl">گیومهٔ فارسی «»<small>قاعدهٔ ۱۹</small></span>
        <label class="switch">
          <input type="checkbox" v-model="opts.opts.fix_guillemets" />
          <span class="slider"></span>
        </label>
      </div>

      <div class="switch-row">
        <span class="lbl">پاراگراف‌بندی<small>شکستن پاراگراف بلندتر از حد (قاعدهٔ ۲)</small></span>
        <label class="switch">
          <input type="checkbox" v-model="opts.opts.paragraphing" />
          <span class="slider"></span>
        </label>
      </div>

      <div class="switch-row">
        <span class="lbl">صداهای محیطی<small>برچسب‌های [سکوت] و … در صورت تشخیص</small></span>
        <label class="switch">
          <input type="checkbox" v-model="opts.opts.sound_tags" />
          <span class="slider"></span>
        </label>
      </div>
    </div>

    <h3 style="margin-top: 20px">🧪 پیش‌نمایش قوانین</h3>
    <p class="hint">متن نمونه را ویرایش کنید تا اثر قوانین را ببینید:</p>
    <div class="field" style="margin-top: 8px">
      <input type="text" v-model="previewIn" dir="rtl" />
    </div>
    <div class="preview-box" dir="rtl">
      <strong>خروجی:</strong> {{ previewOut || "…" }}
    </div>
  </div>
</template>
