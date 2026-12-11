use super::super::{
    MAX_REDIRECTS, Resolver, validate_redirect_chain, validate_url_for_save, validate_url_for_use,
    validate_url_literal,
};

fn resolver_with(entries: &[(&str, &[&str])]) -> Resolver {
    Resolver::new(
        entries
            .iter()
            .map(|(host, addresses)| {
                (
                    (*host).to_owned(),
                    addresses.iter().map(|a| a.parse().unwrap()).collect(),
                )
            })
            .collect(),
    )
}

#[test]
fn ssrf_policy_rejects_private_classes_and_malformed_urls() {
    let resolver = resolver_with(&[]);
    for url in [
        "http://localhost/",
        "http://127.0.0.1/",
        "http://10.0.0.1/",
        "http://172.16.0.1/",
        "http://192.168.1.1/",
        "http://169.254.1.1/",
        "http://169.254.169.254/latest/meta-data/",
        "http://[::1]/",
        "http://[fc00::1]/",
        "http://[fe80::1]/",
        "not a url",
        "https://",
    ] {
        assert!(
            validate_url_for_save(url, &resolver).is_err(),
            "accepted unsafe URL: {url}"
        );
        assert!(
            validate_url_for_use(url, &resolver).is_err(),
            "used unsafe URL: {url}"
        );
    }
}

#[test]
fn ssrf_policy_fails_closed_for_unresolved_hostnames() {
    let resolver = resolver_with(&[]);
    assert!(validate_url_for_save("https://example.com/", &resolver).is_err());
    assert!(validate_url_for_use("https://example.com/", &resolver).is_err());
}

#[test]
fn ssrf_policy_rejects_hostnames_resolving_to_internal_classes() {
    let cases: &[(&str, &[&str])] = &[
        ("internal-loopback.test", &["127.0.0.1"]),
        ("internal-private.test", &["10.0.0.2"]),
        ("internal-linklocal.test", &["169.254.169.254"]),
        ("internal-v4mapped.test", &["::ffff:10.0.0.3"]),
    ];
    for (host, addresses) in cases {
        let resolver = resolver_with(&[(host, addresses)]);
        let url = format!("https://{host}/provider");
        assert!(
            validate_url_for_save(&url, &resolver).is_err(),
            "accepted resolving host: {url}"
        );
        assert!(
            validate_url_for_use(&url, &resolver).is_err(),
            "used resolving host: {url}"
        );
    }
}

#[test]
fn ssrf_policy_rejects_extended_non_public_ip_categories() {
    for url in [
        "http://224.0.0.1/",
        "http://239.255.255.250/",
        "http://100.64.0.1/",
        "http://100.100.100.100/",
        "http://198.18.0.1/",
        "http://198.19.255.255/",
        "http://240.0.0.1/",
        "http://255.255.255.255/",
        "http://192.0.2.1/",
        "http://198.51.100.1/",
        "http://203.0.113.1/",
        "http://0.0.0.0/",
        "http://[ff02::1]/",
        "http://[ff00::1]/",
        "http://[::ffff:224.0.0.1]/",
        "http://[::ffff:100.64.0.1]/",
    ] {
        assert!(
            validate_url_for_save(url, &resolver_with(&[])).is_err(),
            "accepted unsafe URL: {url}"
        );
        assert!(
            validate_url_for_use(url, &resolver_with(&[])).is_err(),
            "used unsafe URL: {url}"
        );
    }
}

#[test]
fn ssrf_policy_rejects_extended_special_use_ipv6_categories() {
    for url in [
        "http://[2001:db8::1]/",
        "http://[2001:2::1]/",
        "http://[2001:10::1]/",
        "http://[2001:20::1]/",
        "http://[2002:7f00:0001::1]/",
        "http://[fec0::1]/",
        "http://[::ffff:2001:db8::1]/",
        "http://[::ffff:fec0::1]/",
    ] {
        assert!(
            validate_url_for_save(url, &resolver_with(&[])).is_err(),
            "accepted unsafe URL: {url}"
        );
        assert!(
            validate_url_for_use(url, &resolver_with(&[])).is_err(),
            "used unsafe URL: {url}"
        );
    }
}

#[test]
fn ssrf_policy_rejects_resolving_hostnames_in_extended_categories() {
    let cases: &[(&str, &[&str])] = &[
        ("internal-multicast.test", &["224.0.0.1"]),
        ("internal-cgnat.test", &["100.64.0.2"]),
        ("internal-benchmark.test", &["198.18.0.3"]),
        ("internal-reserved.test", &["240.0.0.4"]),
        ("internal-broadcast.test", &["255.255.255.255"]),
        ("internal-v6multicast.test", &["ff00::2"]),
        ("internal-v4mapped-cgnat.test", &["::ffff:100.64.0.3"]),
        ("internal-v6doc.test", &["2001:db8::1"]),
        ("internal-v6benchmark.test", &["2001:2::1"]),
        ("internal-v6orchid.test", &["2001:10::1"]),
        ("internal-v6sitelocal.test", &["fec0::1"]),
    ];
    for (host, addresses) in cases {
        let resolver = resolver_with(&[(host, addresses)]);
        let url = format!("https://{host}/provider");
        assert!(
            validate_url_for_save(&url, &resolver).is_err(),
            "accepted resolving host: {url}"
        );
        assert!(
            validate_url_for_use(&url, &resolver).is_err(),
            "used resolving host: {url}"
        );
    }
}

#[test]
fn ssrf_policy_accepts_controlled_public_fixture_at_save_and_use() {
    let resolver = resolver_with(&[("public.test", &["93.184.216.34"])]);
    let url = "https://public.test/provider";
    assert!(validate_url_for_save(url, &resolver).is_ok());
    assert!(validate_url_for_use(url, &resolver).is_ok());
}

#[test]
fn redirect_policy_revalidates_and_rejects_public_to_internal() {
    let public = resolver_with(&[("public.test", &["93.184.216.34"])]);
    let initial = validate_url_for_save("https://public.test/provider", &public).unwrap();
    assert!(validate_redirect_chain(&initial, &["https://public.test/next"], &public).is_ok());

    let mixed = resolver_with(&[
        ("public.test", &["93.184.216.34"]),
        ("internal.test", &["10.0.0.5"]),
    ]);
    let initial = validate_url_for_save("https://public.test/provider", &mixed).unwrap();
    assert!(validate_redirect_chain(&initial, &["https://internal.test/admin"], &mixed).is_err());

    let empty = resolver_with(&[]);
    let initial = validate_url_for_save("https://public.test/provider", &public).unwrap();
    assert!(validate_redirect_chain(&initial, &["https://unknown.test/x"], &empty).is_err());
}

#[test]
fn redirect_policy_rejects_relative_targets_and_redirect_loops() {
    let public = resolver_with(&[("public.test", &["93.184.216.34"])]);
    let initial = validate_url_for_save("https://public.test/provider", &public).unwrap();
    assert!(validate_redirect_chain(&initial, &["relative/path"], &public).is_err());
    let many: Vec<&str> = (0..=MAX_REDIRECTS)
        .map(|_| "https://public.test/hop")
        .collect();
    assert!(validate_redirect_chain(&initial, &many, &public).is_err());
}

#[test]
fn ssrf_policy_rejects_userinfo_trailing_dot_localhost_and_obfuscated_ips() {
    let resolver = resolver_with(&[("public.example", &["93.184.216.34"])]);
    for url in [
        "https://user:secret@93.184.216.34/v1",
        "https://user@public.example/v1",
        "https://public.example@127.0.0.1/v1",
        "http://localhost./",
        "http://api.localhost./",
        "http://2130706433/",
        "http://0177.0.0.1/",
        "http://0x7f.0.0.1/",
        "http://0x7f000001/",
        "http://127.1/",
    ] {
        assert!(
            validate_url_for_save(url, &resolver).is_err(),
            "save should reject {url}"
        );
        assert!(
            validate_url_for_use(url, &resolver).is_err(),
            "use should reject {url}"
        );
        assert!(
            validate_url_literal(url).is_err(),
            "literal guard should reject {url}"
        );
    }
    assert!(validate_url_literal("https://public.example/v1").is_ok());
    assert!(validate_url_literal("https://93.184.216.34/v1").is_ok());
}
