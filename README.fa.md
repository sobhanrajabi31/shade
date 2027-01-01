<div align="center">

# S·H·A·D·E `v0.4.1`

**Stealth Hardened Anti-Detect Engine**

مرورگر حریم خصوصی فوق‌مینیمال، بدون ردپا و هماهنگ با IP با هسته Rust و موتور سخت‌سازی‌شده Gecko.

[English](README.md) · **فارسی**

![Rust](https://img.shields.io/badge/Rust-2021-orange?style=flat-square)
![Gecko](https://img.shields.io/badge/Engine-Firefox%20ESR%20%2F%20Gecko-2563EB?style=flat-square)
![Zero-Trace](https://img.shields.io/badge/Mode-Zero--Trace-10B981?style=flat-square)
![License](https://img.shields.io/badge/License-MPL--2.0-475569?style=flat-square)

</div>

<div dir="rtl">

## معرفی

مرورگرهای عادی با افشای مشخصات سخت‌افزار، زبان، منطقه زمانی، DNS و WebRTC حتی پشت VPN هم قابل ردیابی هستند. `S·H·A·D·E` تمام ترافیک را از یک پروکسی دروازه‌ای Fail-Closed در Rust عبور می‌دهد، هویت را با GeoIP آنلاین در حافظه (RAM-only) روی IP خروجی منطبق می‌کند و هر سشن را در پروفایل یک‌بارمصرف بدون ردپا اجرا می‌کند.

## ویژگی‌های کلیدی

- **پروکسی SOCKS5 محلی و Kill-Switch هوشمند (`Soft-Freeze`):** در حالت `Armed`/`Tripped` تمام ترافیک را می‌بندد (`REP=0x02`)، دستورات `BIND`/`UDP ASSOCIATE` را رد می‌کند (`0x07`) و بدون بستن تب‌ها، پس از بازگشت همان IP (`StrictIp`) یا کشور غیرممنوع (`--block-countries`) خودکار ادامه می‌دهد (`--kill-on-trip` اختیاری).
- **تشخیص رویدادمحور VPN و System Proxy:** حالت تونل (TUN) یا پروکسی سیستم‌عامل را خودکار تشخیص می‌دهد، به رویدادهای `NotifyRouteChange` / `RegNotifyChangeKeyValue` ویندوز و خطای پروکسی بالادستی واکنش آنی نشان می‌دهد و چک پس‌زمینه آرام ۳۰ ثانیه‌ای دارد.
- **DNS رمزنگاری‌شده داخل تونل (بدون DNS سیستم‌عامل و ECS):** رزولور RFC 8484 DoH با اندپوینت‌های IP-literal (`1.1.1.1`، `8.8.8.8`، `9.9.9.9`)، `ARCOUNT = 0` و کش RAM-only (`30–300s`).
- **تشخیص هوشمند IPv6 و مسدودسازی نشت:** تفکیک IPv6 هم‌کشور داخل تونل از نشت واقعی، همراه با بستن `loopback`، `RFC1918`، `CGNAT`، `link-local`، `multicast`، IPv6 داخل گیت‌وی و حملات DNS Rebinding (`REP=0x02`).
- **GeoIP آنلاین در حافظه (RAM-only) و ASN:** دریافت کشور، شهر، منطقه زمانی، زبان و ASN/سازمان از `api.ip.sb` (با Fallback روی `ipwho.is`) بدون ذخیره هیچ فایل `.mmdb` روی دیسک.
- **مرورگر Ghost بدون ردپا (`shade launch`):** اجرای Firefox ESR پرتابل در پروفایل موقت با Ghost UI تاریک فوق‌مینیمال، محافظت بومی C++ (`FPP`) و حذف سرویس‌های اضافی موزیلا در لحظه اجرا.
- **داشبورد زنده Ghost HUD و دکمه یک‌کلیک Burn:** صفحه کنترل محلی با احراز هویت توکنی که وضعیت لحظه‌ای Kill-Switch و شمارنده درخواست‌های مسدودشده را نمایش می‌دهد، با ری‌لانچ فوری `Burn & New Session` و مسدودسازی بی‌صدای ترافیک پس‌زمینه موزیلا.
- **سخت‌سازی عمیق اثرانگشت و ابزار ممیزی آفلاین:** مسدودسازی نشت تایم‌زون واقعی ویندوز از طریق FPP بومی C++، هم‌ترازی کامل زبان در HTTP/JS/Worker/Intl، محدودسازی فونت‌های سیستم‌عامل، حذف اطلاعات GPU از WebGL، پارتیشن کامل شبکه/کوکی و مجموعه ممیزی آفلاین `tools/stealth-harness/` و `tools/shade-qa-mcp/`.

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

برای حالت مرورگر (`shade launch`)، نسخه پرتابل رسمی Firefox ESR را داخل پوشه `engine/` (مثلاً `engine/core/firefox.exe`) کنار `shade` استخراج کنید یا فایرفاکس را نصب داشته باشید. هیچ تغییری روی پوشه `core/` اعمال نمی‌شود.

دستورات CLI:

<div dir="ltr">

```bash
shade launch [--url <url>] [--block-countries <CSV>] [--kill-on-trip] [--webrtc off|proxy] [--proxy <url>] [--direct-tunnel] [--engine <path>]
shade status
shade probe [--proxy <url>] [--direct-tunnel]
shade lookup <ip> [--proxy <url>] [--direct-tunnel]
shade gateway [--port <u16>] [--proxy <url>] [--direct-tunnel] [--interval <secs>] [--block-countries <CSV>] [--doh-url <https://...>] [--system-dns] [--allow-ipv6-leak]
```

</div>

## انتشار و نسخه‌گذاری

نسخه اصلی فقط در `Cargo.toml` (`[workspace.package].version`) بر اساس استاندارد **SemVer 2.0.0** (`MAJOR.MINOR.PATCH[-channel][+sha]`) تعریف می‌شود.

- پوش روی `main`/`master` نسخه رسمی `vMAJOR.MINOR.PATCH` را منتشر می‌کند.
- پوش روی `stage/**` نسخه کاندید انتشار (`vMAJOR.MINOR.PATCH-rc`) را می‌سازد.
- پوش روی `feat/**`، `fix/**` و `hotfix/**` نسخه پیش‌انتشار (`vMAJOR.MINOR.PATCH-test`) را می‌سازد.
- اسکریپت `scripts/version.py` قالب SemVer 2.0.0، وجود بخش در `CHANGELOG.md`، متادیتای `+SHA` و قفل جلوگیری از پوش روی نسخه رسمی منتشرشده را خودکار بررسی می‌کند.
- اسکریپت `scripts/render_release_notes.py` متن کاربرپسند Release (`Highlights` + جدول دانلود + `Rollback-Lock`) و توضیح تگ‌ها را از [CHANGELOG.md](CHANGELOG.md) تولید می‌کند.

## محدودیت‌های فعلی

- نسخه `v0.4.1` مرورگر Ghost را روی Firefox ESR / Gecko رسمی بدون تغییر باینری (`user.js` + `userChrome.css` + FPP بومی C++ + Ghost HUD زنده) اجرا می‌کند؛ پچ‌های اختصاصی C++ مربوط به فاز ۶ هستند.
- بسته‌های macOS امضای ad-hoc دارند.
- مرورگر نمی‌تواند اعتبار ASN یا دیتاسنتری بودن IP سرور VPN را تغییر دهد.

## لایسنس

[MPL-2.0](LICENSE)

</div>
