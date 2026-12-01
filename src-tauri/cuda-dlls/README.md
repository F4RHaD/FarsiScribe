# cuda-dlls

این پوشه در بیلد CUDA توسط CI پر می‌شود (DLLهای زمان‌اجرای CUDA Toolkit:
`cudart64_*.dll`, `cublas64_*.dll`, `cublasLt64_*.dll`) و طبق
`tauri.conf.json` → `bundle.resources` کنار `FarsiScribe.exe` نصب می‌شوند
تا برنامه بدون نصب CUDA Toolkit روی سیستم کاربر اجرا شود.

در بیلد عادی (CPU) این پوشه خالی است و هیچ فایلی باندل نمی‌شود.
(رانر گیت‌هاب CUDA 12.x نصب می‌کند؛ نام DLLها با نسخه toolkit سازگار است.)
