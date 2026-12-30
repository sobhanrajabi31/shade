<div align="center">

# S·H·A·D·E `v0.1.0`

**Stealth Hardened Anti-Detect Engine**

مرورگر حریم خصوصی فوق‌مینیمال، بدون ردپا و هماهنگ با IP با هسته Rust و موتور سبک‌شده Gecko.

[English](README.md) · **فارسی**

![Rust](https://img.shields.io/badge/Rust-2021-orange?style=flat-square)
![Gecko](https://img.shields.io/badge/Engine-Gecko%20%2F%20Firefox%20ESR-2563EB?style=flat-square)
![Zero-Trace](https://img.shields.io/badge/Mode-Zero--Trace-10B981?style=flat-square)
![License](https://img.shields.io/badge/License-MPL--2.0-475569?style=flat-square)

</div>

<div dir="rtl">

## معرفی

مرورگرهای عادی با افشای مشخصات سخت‌افزار، زبان، منطقه زمانی، DNS و WebRTC حتی پشت VPN هم قابل ردیابی هستند. `S·H·A·D·E` تمام ترافیک را از یک پروکسی دروازه‌ای Fail-Closed در Rust عبور می‌دهد، هویت را با GeoIP آفلاین روی IP خروجی منطبق می‌کند و هر سشن را در پروفایل یک‌بارمصرف بدون ردپا اجرا می‌کند.

## ویژگی‌های کلیدی

- **پروکسی SOCKS5 محلی و Kill-Switch:** در حالت `Armed`/`Tripped` تمام ترافیک را می‌بندد، دستورات `BIND`/`UDP ASSOCIATE` را رد می‌کند (`0x07`) و با قطع یا تغییر IP سرور VPN، سوکت‌های TCP باز را فوراً قطع می‌کند.
- **DNS رمزنگاری‌شده داخل تونل (بدون DNS سیستم‌عامل و ECS):** رزولور RFC 8484 DoH با اندپوینت‌های IP-literal (`1.1.1.1`، `8.8.8.8`، `9.9.9.9`)، `ARCOUNT = 0` و کش RAM-only (`30–300s`).
- **مسدودسازی نشت و شبکه محلی:** بستن `loopback`، `RFC1918`، `CGNAT`، `link-local`، `multicast`، IPv6 Dual-Stack و حملات DNS Rebinding (`REP=0x02`).
- **GeoIP آفلاین با همگام‌سازی خودکار:** خواننده MMDB v2 بدون وابستگی خارجی همراه با دانلود/به‌روزرسانی خودکار کنار فایل اجرایی، بررسی SHA-256 و نوار پیشرفت زنده TrueColor.
- **کنسول تعاملی رنگی (`v0.1.1-test`):** بنر سه‌بعدی، صفحات اختصاصی برای هر گزینه، باز شدن خودکار ترمینال با دابل‌کلیک در لینوکس و نمایش تراز‌شده وضعیت‌ها.

## معماری و نقشه راه

- مشخصات معماری و زیرسیستم‌ها: [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md)
- نقشه راه فازبه‌فاز (فاز ۰ تا ۶): [docs/ROADMAP.md](docs/ROADMAP.md)

## نصب و اجرای سریع

آخرین بسته پلتفرم خود را از [Releases](https://github.com/sobhanrajabi31/shade/releases) دانلود کنید؛ نیازی به نصب نیست.

| پلتفرم | فایل | اجرا |
| --- | --- | --- |
| Windows x64 | `SHADE-Windows-x64.zip` | اکسترکت کنید و روی `shade.exe` دابل‌کلیک کنید |
| Linux x64 | `SHADE-Linux-x64.tar.gz` | اکسترکت، `chmod +x shade` و دابل‌کلیک یا `./shade` |
| macOS ARM64 | `SHADE-macOS-ARM64.zip` | اکسترکت `SHADE.app` (امضای ad-hoc، بدون notarization) |
| macOS Intel | `SHADE-macOS-Intel.zip` | اکسترکت `SHADE.app` (امضای ad-hoc، بدون notarization) |
| دیتابیس GeoIP آفلاین | `shade-geoip.mmdb.gz` + `.sha256` | در اولین اجرا خودکار کنار فایل اجرایی دانلود می‌شود |

## انتشار و نسخه‌گذاری

نسخه اصلی فقط در `Cargo.toml` (`[workspace.package].version`) تعریف می‌شود.

- پوش روی `main`/`master` نسخه رسمی `v<version>` را منتشر می‌کند.
- پوش روی برنچ‌های `feat/**`، `fix/**`، `hotfix/**` و `stage/**` نسخه پیش‌انتشار `v<version>-test` را می‌سازد.
- اسکریپت `scripts/render_release_notes.py` متن کاربرپسند Release (`Highlights` + جدول دانلود + `Rollback-Lock`) و توضیح تگ‌ها را از [CHANGELOG.md](CHANGELOG.md) تولید می‌کند.

## محدودیت‌های فعلی

- در سری `v0.1.x` فقط هسته شبکه Rust و کنسول تعاملی ارائه می‌شود؛ موتور مرورگر (Gecko/Camoufox) از فاز ۲ (`v0.2.0`) متصل می‌شود.
- بسته‌های macOS امضای ad-hoc دارند.
- مرورگر نمی‌تواند اعتبار ASN یا دیتاسنتری بودن IP سرور VPN را تغییر دهد.

## لایسنس

[MPL-2.0](LICENSE)

</div>
