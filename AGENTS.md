# AGENTS.md

แนวทางสำหรับ AI coding agent และนักพัฒนาที่ทำงานใน `smsmax-rust` ซึ่งเป็น crate [`smsmax`](https://crates.io/crates/smsmax) ภาพรวมและวิธีใช้อยู่ใน [README.md](README.md)

## กฎการปรับเวอร์ชัน

**ทุกครั้งที่แก้ไขหรืออัปเดต crate แล้ว build ต้องปรับ `version` ใน `Cargo.toml` ให้เหมาะสม ใน commit เดียวกับการแก้** ทำได้เลยโดยไม่ต้องรอให้สั่ง

| การเปลี่ยน | ปรับ | ตัวอย่าง |
| --- | --- | --- |
| เข้ากันไม่ได้กับของเดิม: ลบ เปลี่ยนชื่อ หรือเปลี่ยน signature ของ item สาธารณะ หรือเปลี่ยนพฤติกรรมที่แอปพึ่งอยู่ | minor | `0.1.3` → `0.2.0` |
| เพิ่มความสามารถ: endpoint, method, ฟิลด์ หรือ feature ใหม่ หรือขึ้น `rust-version` | minor | `0.1.3` → `0.2.0` |
| แก้บั๊ก, อัปเดต dependency, เอกสาร, ตัวอย่าง, test หรืองานภายในที่ไม่เปลี่ยน API สาธารณะ | patch | `0.1.3` → `0.1.4` |

ตารางนี้ใช้ระหว่าง `0.x` ตั้งแต่ `1.0.0` เป็นต้นไป การเปลี่ยนที่เข้ากันไม่ได้ต้องขึ้น major

- **ถ้ามีหลายอย่างใน change เดียว** ใช้ระดับที่สูงที่สุดครั้งเดียว
- **build ซ้ำโดยไม่ได้แก้อะไร** ไม่ต้องปรับเวอร์ชัน และแก้แค่ `AGENTS.md` หรือ `.gitignore` ก็ไม่ต้องปรับ
- **หลังปรับ** รัน `cargo check` เพื่อให้ `Cargo.lock` ได้เวอร์ชันใหม่ และ commit ไปพร้อมกัน
- **ถ้าขึ้น minor** แก้บรรทัดติดตั้งใน README (`smsmax = "0.1"`) ให้ตรงด้วย
- **เลขเวอร์ชันอยู่ใน `Cargo.toml` ที่เดียว** `User-Agent` อ่านจาก `CARGO_PKG_VERSION` ห้ามเขียนเลขซ้ำในโค้ด
- **เวอร์ชันที่ publish แล้วใช้เลขซ้ำไม่ได้** crates.io ไม่ให้ทับหรือลบ ทำได้แค่ `cargo yank`
- **ปรับเวอร์ชันไม่ได้แปลว่าให้ publish** commit, push และ `cargo publish` เมื่อเจ้าของสั่งเท่านั้น

## ตรวจก่อนจบงาน

```bash
cargo fmt --check
cargo clippy --all-targets -- -D warnings
cargo test
RUSTDOCFLAGS="-D warnings" cargo doc --no-deps
cargo +1.85 check
```
