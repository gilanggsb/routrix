# Generates testset-id.jsonl and testset-en.jsonl. All names/addresses are fictional or generic.
import json, sys, os
out = sys.argv[1]
P, A = "person", "address"
ID = [
 ("Tolong buatkan surat undangan rapat untuk Budi Santoso, kepala divisi keuangan.", [("Budi Santoso", P)]),
 ("Kirim paket ke Siti Nurhaliza, Jl. Melati No. 5, RT 03/RW 07, Kel. Jatiwaringin, Kec. Pondok Gede, Kota Bekasi, Jawa Barat 17111.", [("Siti Nurhaliza", P), ("Jl. Melati No. 5, RT 03/RW 07, Kel. Jatiwaringin, Kec. Pondok Gede, Kota Bekasi, Jawa Barat 17111", A)]),
 ("Pak Agus minta laporan penjualan bulan ini dikirim sebelum Jumat.", [("Agus", P)]),
 ("Ibu Ratna Dewi tinggal di Jalan Sudirman Kav. 52-53, Jakarta Selatan.", [("Ratna Dewi", P), ("Jalan Sudirman Kav. 52-53, Jakarta Selatan", A)]),
 ("Saya Made Wirawan dari Denpasar, mau tanya soal tagihan listrik.", [("Made Wirawan", P)]),
 ("Buatkan biodata singkat untuk I Gusti Ngurah Putra yang akan jadi pembicara seminar.", [("I Gusti Ngurah Putra", P)]),
 ("Alamat pengiriman: Jl. Kenanga Raya No. 12A, Kel. Sukamaju, Kec. Cilodong, Kota Depok 16415.", [("Jl. Kenanga Raya No. 12A, Kel. Sukamaju, Kec. Cilodong, Kota Depok 16415", A)]),
 ("Tolong koreksi email ini: 'Dengan hormat, Bapak Hendra Gunawan, kami ingin mengonfirmasi jadwal wawancara.'", [("Hendra Gunawan", P)]),
 ("Pelanggan atas nama Dewi Lestari komplain karena pesanannya belum sampai ke Perumahan Griya Asri Blok C2 No. 8, Sidoarjo.", [("Dewi Lestari", P), ("Perumahan Griya Asri Blok C2 No. 8, Sidoarjo", A)]),
 ("Ringkas percakapan antara Andi dan Rina tentang rencana liburan ke Yogyakarta.", [("Andi", P), ("Rina", P)]),
 ("Data karyawan: nama Joko Susilo, alamat Jl. Merdeka Barat No. 17, Bandung, Jawa Barat 40117.", [("Joko Susilo", P), ("Jl. Merdeka Barat No. 17, Bandung, Jawa Barat 40117", A)]),
 ("Bu Sri sudah transfer uang sewa kos untuk bulan Desember.", [("Sri", P)]),
 ("Tolong terjemahkan ke bahasa Inggris: Saya tinggal di Jalan Gajah Mada No. 101, Semarang.", [("Jalan Gajah Mada No. 101, Semarang", A)]),
 ("Dr. Bambang Wijaya akan memimpin operasi besok pagi di ruang 3.", [("Bambang Wijaya", P)]),
 ("Kontrak sewa ruko di Jl. Pemuda No. 45, RT 01/RW 02, Kec. Genteng, Surabaya ditandatangani oleh Teguh Prasetyo.", [("Jl. Pemuda No. 45, RT 01/RW 02, Kec. Genteng, Surabaya", A), ("Teguh Prasetyo", P)]),
 ("Mas Rizky, tolong cek lagi kode di branch feature-login ya.", [("Rizky", P)]),
 ("Nyoman Sudarsana dan Ketut Arini akan hadir di pernikahan kami.", [("Nyoman Sudarsana", P), ("Ketut Arini", P)]),
 ("Kirim undangan ke Komplek Taman Harapan Indah Blok F/23, Kel. Pejuang, Kec. Medan Satria, Bekasi.", [("Komplek Taman Harapan Indah Blok F/23, Kel. Pejuang, Kec. Medan Satria, Bekasi", A)]),
 ("Tolong buat CV untuk Putri Ayu Lestari, lulusan teknik informatika.", [("Putri Ayu Lestari", P)]),
 ("Rumah orang tua saya di Dusun Krajan RT 02/RW 01, Desa Sumbersari, Kec. Kencong, Kab. Jember.", [("Dusun Krajan RT 02/RW 01, Desa Sumbersari, Kec. Kencong, Kab. Jember", A)]),
 ("Saudara Fajar Nugroho dipanggil ke ruang HRD jam 10.", [("Fajar Nugroho", P)]),
 ("Kurir tidak menemukan alamat Jl. Anggrek III Gg. Mawar No. 7, Medan.", [("Jl. Anggrek III Gg. Mawar No. 7, Medan", A)]),
 ("Halo, nama saya Yohanes Simanjuntak, saya mau reset password akun saya.", [("Yohanes Simanjuntak", P)]),
 ("Tolong tulis ucapan ulang tahun untuk Nenek Suminah yang ke-80.", [("Suminah", P)]),
 ("Kantor cabang baru kami di Gedung Graha Niaga Lt. 5, Jl. Jend. Sudirman Kav. 58, Jakarta 12190.", [("Gedung Graha Niaga Lt. 5, Jl. Jend. Sudirman Kav. 58, Jakarta 12190", A)]),
 ("Ahmad Fauzi dan Nur Aisyah akan menikah di Masjid Al-Ikhlas bulan depan.", [("Ahmad Fauzi", P), ("Nur Aisyah", P)]),
 ("Bagaimana cara membuka rekening di Bank Mandiri secara online?", []),
 ("Bandingkan tarif Gojek dan Grab untuk perjalanan 10 km.", []),
 ("Kenapa fungsi ini error? `const userName = req.body.userName; if (!userName) throw new Error('missing');`", []),
 ("Tolong jelaskan isi file /home/deploy/app/config/database.yml dan cara mengubah port.", []),
 ("Cuaca di Bandung minggu ini katanya hujan terus, cocok untuk ngopi.", []),
 ("Buat ringkasan laporan keuangan Telkom Indonesia kuartal ketiga.", []),
 ("Apa perbedaan Tokopedia dan Shopee untuk penjual UMKM?", []),
 ("Refactor kode Python ini: def get_address(user): return user.address.street", []),
 ("Harga saham BBCA naik 2% setelah pengumuman dividen.", []),
 ("Jakarta dan Surabaya adalah kota terbesar di Indonesia.", []),
 ("Rekomendasikan resep rendang yang tidak terlalu pedas.", []),
 ("Jalankan perintah git checkout -b fix/alamat-validation lalu push ke origin.", []),
 ("Apa arti pesan error 'Connection refused' di PostgreSQL port 5432?", []),
 ("Tulis puisi pendek tentang hujan di bulan Desember.", []),
]
EN = [
 ("Please draft a reply to Michael Turner about the delayed invoice.", [("Michael Turner", P)]),
 ("Ship the order to Sarah Johnson, 742 Evergreen Terrace, Springfield, IL 62704.", [("Sarah Johnson", P), ("742 Evergreen Terrace, Springfield, IL 62704", A)]),
 ("Summarize this meeting between Dr. Emily Carter and Tom Reyes.", [("Emily Carter", P), ("Tom Reyes", P)]),
 ("My new address is 15 Baker Lane, Apt 4B, Portland, OR 97205.", [("15 Baker Lane, Apt 4B, Portland, OR 97205", A)]),
 ("Can you write a recommendation letter for Daniel Kim?", [("Daniel Kim", P)]),
 ("The tenant, Laura Mitchell, lives at 88 Harbor Road, Unit 12, Boston, MA 02110.", [("Laura Mitchell", P), ("88 Harbor Road, Unit 12, Boston, MA 02110", A)]),
 ("Translate to Indonesian: Mr. Robert Hayes will arrive on Monday.", [("Robert Hayes", P)]),
 ("Send the contract to our office at 1200 Market Street, Suite 300, San Francisco, CA 94102.", [("1200 Market Street, Suite 300, San Francisco, CA 94102", A)]),
 ("Ask Priya to review the pull request before lunch.", [("Priya", P)]),
 ("Customer James O'Connor says the package never reached 9 Willow Court, Leeds LS6 2AB.", [("James O'Connor", P), ("9 Willow Court, Leeds LS6 2AB", A)]),
 ("Write a birthday message for my grandmother, Margaret Ellis.", [("Margaret Ellis", P)]),
 ("Kevin and Anna Schmidt moved to 3 Rue des Lilas, 75011 Paris.", [("Kevin", P), ("Anna Schmidt", P), ("3 Rue des Lilas, 75011 Paris", A)]),
 ("Hi, I'm Carlos Mendez and I need help resetting my password.", [("Carlos Mendez", P)]),
 ("How do I open an account with Bank of America online?", []),
 ("Compare Uber and Lyft pricing for airport rides.", []),
 ("Why does this fail? `let userAddress = form.get('address'); console.log(userAddress)`", []),
 ("Explain the contents of /etc/nginx/sites-available/default.", []),
 ("London is expensive in the summer, any budget travel tips?", []),
 ("Summarize Apple's latest earnings report.", []),
 ("Write a short poem about autumn rain.", []),
]
def dump(rows, path):
    with open(path, "w") as f:
        for t, ents in rows:
            for e, _ in ents: assert e in t, (e, t)
            f.write(json.dumps({"text": t, "entities": [{"text": e, "label": l} for e, l in ents]}, ensure_ascii=False) + "\n")
dump(ID, os.path.join(out, "testset-id.jsonl")); dump(EN, os.path.join(out, "testset-en.jsonl"))
print(len(ID), sum(1 for _, e in ID if not e), len(EN), sum(1 for _, e in EN if not e))
