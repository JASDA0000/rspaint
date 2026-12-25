# RSPaint

[English](README.md) | ไทย

โปรแกรมวาดและแต่งภาพแบบ Paint เขียนด้วย Rust มีเลเยอร์ Grid และ Snap ฟรีและเปิดโค้ด (MIT)

![หน้าจอ RSPaint](assets/screenshot-th.png)

## ทำอะไรได้

- เลเยอร์: ความทึบ ล็อก ซ่อน เรียงลำดับ รวม พลิก หมุน
- ลากไฟล์รูปมาวางเป็นเลเยอร์ แล้วย้ายหรือย่อขยายโดยดูดติด Grid ขอบ และกึ่งกลางของรูปอื่น
- เลือกพื้นที่แล้วลบได้ทั้งขอบคม ขอบฟุ้ง เนียนไปกับพื้นหลัง หรือเบลอเป็นเม็ด สองแบบหลังเลือกทำเฉพาะข้อความได้ (ไม่ใช้ AI ทำในเครื่องทั้งหมด)
- แปรง ยางลบ ถังสี ดูดสี เส้น รูปทรง และข้อความภาษาไทย
- ขยับด้วยลูกศร กดค้างแล้วเร็วขึ้นเรื่อย ๆ
- หน้าจอภาษาไทยและอังกฤษ เริ่มตามภาษาของเครื่อง เปลี่ยนได้ที่เมนู **มุมมอง**
- เก็บงานพร้อมเลเยอร์เป็น `.ora` (OpenRaster) และส่งออกเป็น PNG, JPG, WebP, BMP

รายการเครื่องมือและปุ่มลัดอยู่ในเมนู **วิธีใช้**

## ติดตั้ง

ดาวน์โหลดจากหน้า [Releases](https://github.com/JASDA0000/rspaint/releases)

**macOS:** เปิด `RSPaint-macos.dmg` แล้วลาก RSPaint ไปวางที่ Applications ใช้ได้ทั้ง Mac ชิป Apple และ Intel

แอปนี้ยังไม่ได้ผ่านการตรวจ (notarize) จาก Apple ครั้งแรก macOS จึงจะไม่ยอมเปิด ให้ลองเปิดหนึ่งครั้ง แล้วไปที่ System Settings → Privacy & Security → **Open Anyway** ([วิธีของ Apple](https://support.apple.com/en-us/102445)) ทำเฉพาะเมื่อดาวน์โหลดจาก repo นี้และตรวจไฟล์แล้ว

**Windows:** เปิด `RSPaint-windows-x64-setup.exe` ไม่ต้องใช้สิทธิ์ผู้ดูแลเครื่อง ติดตั้งแล้วมีในเมนู Start และถอนได้ที่ Settings → Apps ไฟล์ยังไม่ได้เซ็น SmartScreen จึงอาจเตือน

**Linux:** build เองตามด้านล่าง และต้องมีฟอนต์ไทย เช่น `fonts-thai-tlwg`

## ตรวจว่าไฟล์เป็นของจริง

ไฟล์ใน Releases สร้างโดย GitHub Actions จากโค้ดใน repo นี้ ตรวจได้ด้วย [GitHub CLI](https://cli.github.com):

```bash
gh attestation verify RSPaint-macos.dmg --repo JASDA0000/rspaint
```

หรือเทียบค่า SHA-256 กับ `SHA256SUMS.txt`

## ความเป็นส่วนตัว

RSPaint ไม่มีโค้ดส่งข้อมูลออกอินเทอร์เน็ต ไม่เก็บสถิติ และไม่อัปเดตตัวเอง แอปอ่านและเขียนเฉพาะไฟล์ที่คุณเลือก อ่านฟอนต์ในเครื่อง ใช้คลิปบอร์ดเมื่อคุณคัดลอกหรือวาง และจำภาษาที่คุณเลือกไว้ในโฟลเดอร์ข้อมูลของแอป

ถ้าโปรแกรมป้องกันไวรัสเตือน กรุณาเปิด Issue พร้อมชื่อโปรแกรม ชื่อที่ตรวจพบ และเวอร์ชันของ RSPaint

## Build เอง

ต้องมี [Rust](https://rustup.rs) รุ่นล่าสุด

```bash
cargo run --release
```

```bash
cargo test
```

สร้าง `RSPaint.app` และ `RSPaint-macos.dmg` บน macOS:

```bash
./bundle-macos.sh
```

## สัญญาอนุญาต

[MIT](LICENSE) ส่วนไลบรารีและฟอนต์ที่รวมมาด้วยอยู่ใน [THIRD-PARTY-LICENSES.txt](THIRD-PARTY-LICENSES.txt)
