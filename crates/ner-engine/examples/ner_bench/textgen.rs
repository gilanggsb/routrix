//! Seeded prose with person names and addresses, Indonesian and English. Unique per seed.

struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }

    fn pick<'a>(&mut self, list: &[&'a str]) -> &'a str {
        list[(self.next() % list.len() as u64) as usize]
    }

    fn num(&mut self, max: u64) -> u64 {
        self.next() % max + 1
    }
}

const FIRST: &[&str] = &[
    "Budi", "Siti", "Agus", "Dewi", "Rizky", "Putri", "Hendra", "Maya", "John", "Emily", "David",
    "Sarah", "Michael", "Anna",
];
const LAST: &[&str] = &[
    "Santoso", "Wijaya", "Pratama", "Lestari", "Hidayat", "Nugroho", "Smith", "Johnson", "Miller",
    "Brown", "Taylor", "Kusuma",
];
const STREET: &[&str] = &[
    "Melati",
    "Mawar",
    "Sudirman",
    "Diponegoro",
    "Merdeka",
    "Kenanga",
    "Thamrin",
    "Gatot Subroto",
];
const CITY: &[&str] = &[
    "Jakarta Selatan",
    "Bandung",
    "Surabaya",
    "Yogyakarta",
    "Medan",
    "Semarang",
    "Denpasar",
];
const TEMPLATES: &[&str] = &[
    "Halo, saya {n}. Tolong kirim paketnya ke Jl. {s} No. {k}, {c}, ya.",
    "Please ask {n} to review the invoice before Friday. The office is at {k} {s} Street, {c}.",
    "Kemarin {n} bertemu {m} di kantor untuk membahas anggaran proyek tahun depan.",
    "The meeting with {n} and {m} moved to Tuesday, and the team will join by video call.",
    "Alamat penagihan: Jl. {s} No. {k}, RT 0{r}/RW 0{r}, {c}. Hubungi {n} jika ada kendala.",
    "Sistem akan memproses permintaan ini setelah data diverifikasi dan laporan harian selesai.",
    "Can you summarize the quarterly report and list the three main risks for the release?",
];

fn fill(template: &str, rng: &mut Rng) -> String {
    let mut name = || format!("{} {}", rng.pick(FIRST), rng.pick(LAST));
    let (n, m) = (name(), name());
    template
        .replace("{n}", &n)
        .replace("{m}", &m)
        .replace("{s}", rng.pick(STREET))
        .replace("{c}", rng.pick(CITY))
        .replace("{k}", &rng.num(200).to_string())
        .replace("{r}", &rng.num(9).to_string())
}

/// About `bytes` bytes of text for one request.
pub fn generate(seed: u64, bytes: usize) -> String {
    let mut rng = Rng(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1);
    let mut out = String::with_capacity(bytes + 200);
    while out.len() < bytes {
        let template = rng.pick(TEMPLATES);
        out.push_str(&fill(template, &mut rng));
        out.push(if rng.num(5) == 1 { '\n' } else { ' ' });
    }
    out
}
