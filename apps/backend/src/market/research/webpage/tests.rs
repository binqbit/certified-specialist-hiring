use super::{
    content::{extract, Media},
    destination::{approved, public_ip},
    *,
};
use reqwest::header::HeaderValue;

fn media(value: &str) -> Result<Media, PageError> {
    Media::from_header(Some(&HeaderValue::from_str(value).unwrap()))
}

#[test]
fn restricts_scheme_port_credentials_host_and_signed_link() {
    for input in [
        "http://example.com/page",
        "https://example.com:444/page",
        "https://account@example.com/page",
        "https://account:pass@example.com/page",
        "https://metadata.google.internal/",
        "https://local/",
        "https://test.localhost",
        "https://abc.home.arpa",
        "https://[fe80::1]/",
        "https://127.1/",
        "https://2130706433/",
        "https://[::ffff:c000:201]",
        "https://examp\nle.com/",
        "https://example.com/a?X-Amz-Signature=secret",
        "https://example.com\\abc",
        "https://168.63.129.16/",
    ] {
        assert!(normalize(input).is_none(), "{input}");
    }
    assert_eq!(
        normalize("https://EXAMPLE.com:443/project?q=1#section")
            .unwrap()
            .as_str(),
        "https://example.com/project?q=1"
    );
    assert!(normalize("https://例子.com/portfolio").is_some());
}

#[test]
fn rejects_all_mixed_or_non_public_resolution_results() {
    for ip in [
        "0.0.0.0",
        "10.1.2.3",
        "100.100.100.200",
        "127.0.0.1",
        "169.254.169.254",
        "172.16.1.2",
        "192.0.0.170",
        "192.0.2.1",
        "192.88.99.1",
        "192.168.1.1",
        "198.18.3.1",
        "198.51.100.1",
        "203.0.113.1",
        "224.0.0.1",
        "240.0.0.1",
        "255.255.255.255",
        "::",
        "::1",
        "::ffff:127.0.0.1",
        "fc00::1",
        "fe80::1",
        "ff02::1",
        "64:ff9b::a00:1",
        "2001::1",
        "2001:db8::1",
        "2002:a00:1::",
        "3fff:0:1::a",
        "2001:4860:1:2:0:5efe:a00:1",
    ] {
        assert!(!public_ip(ip.parse().unwrap()), "{ip}");
    }
    for ip in ["1.1.1.1", "2001:4860:4860::8888", "2606:4700::1111"] {
        assert!(public_ip(ip.parse().unwrap()), "{ip}");
    }
    let public = "1.1.1.1:443".parse().unwrap();
    let local = "127.0.0.1:443".parse().unwrap();
    assert_eq!(approved([public, local]), Err(PageError::InvalidUrl));
    assert_eq!(approved([public, public]), Ok(vec![public]));
    assert_eq!(approved([]), Err(PageError::Unavailable));
}

#[test]
fn validates_each_relative_or_absolute_redirect() {
    let origin = normalize("https://example.com/work/index.html").unwrap();
    assert_eq!(
        redirect_url(&origin, "../published#part").unwrap().as_str(),
        "https://example.com/published"
    );
    assert_eq!(
        redirect_url(&origin, "//127.0.0.1/"),
        Err(PageError::InvalidUrl)
    );
    assert_eq!(
        redirect_url(&origin, "http://example.com"),
        Err(PageError::InvalidUrl)
    );
    assert_eq!(
        redirect_url(&origin, "https://name:key@example.com"),
        Err(PageError::InvalidUrl)
    );
}

#[test]
fn extracts_main_text_without_executing_or_collecting_unrelated_content() {
    let url = normalize("https://example.com/sample").unwrap();
    let page=extract(br#"<head><title>Project results</title><style>css</style></head>
        <body><header>Banner</header><div>Generic outside</div><main><article><header><h1>CSV work</h1></header>
        <div>We found <strong>seven</strong> errors &amp; reported fixes.</div>
        <script>script text</script><div aria-hidden='TRUE'>private</div><div hidden>hidden</div>
        <div style='display: None !important'>no render</div><nav>Links</nav><details open><summary>Notes</summary>Reviewed</details>
        <details><summary>Public note</summary>Closed detail</details><form>input labels</form><address>Street</address><svg>vector</svg>
        <img src="https://hidden.invalid/">Contact alice@example.com or @alice, +1 (415) 555-1212.
        </article></main><footer>Menus</footer></body>"#, media("text/html; charset=UTF-8").unwrap(),url.clone()).unwrap();
    assert_eq!(page.final_url, url.as_str());
    assert_eq!(page.title, "Project results");
    assert!(page
        .excerpt
        .contains("CSV work We found seven errors & reported fixes."));
    assert!(page.excerpt.contains("Notes Reviewed"));
    for omitted in [
        "Closed detail",
        "Banner",
        "Generic",
        "script",
        "private",
        "no render",
        "Links",
        "Menus",
        "input labels",
        "Street",
        "vector",
        "hidden",
        "alice",
        "415",
        "555",
    ] {
        assert!(
            !page.excerpt.contains(omitted),
            "{omitted}: {}",
            page.excerpt
        );
    }
}

#[test]
fn supports_plain_text_and_declared_charsets_rejects_binary_or_empty_pages() {
    let url = normalize("https://example.com/example").unwrap();
    let page = extract(
        b"R\xe9sum\xe9 for project",
        media("text/plain; charset=windows-1252").unwrap(),
        url.clone(),
    )
    .unwrap();
    assert_eq!(page.excerpt, "Résumé for project");
    assert_eq!(page.title, "Résumé for project");
    let html = b"<meta charset=windows-1252><article><h1>R\xe9sum\xe9</h1>Report.</article>";
    assert_eq!(
        extract(html, media("text/html").unwrap(), url.clone())
            .unwrap()
            .title,
        "Résumé"
    );
    for ty in [
        "application/json",
        "application/pdf",
        "image/svg+xml",
        "text/javascript",
        "text/html; charset=unknown",
    ] {
        assert!(
            matches!(media(ty), Err(PageError::UnsupportedContent)),
            "{ty}"
        );
    }
    assert!(matches!(
        extract(b"\0binary", media("text/plain").unwrap(), url.clone()),
        Err(PageError::UnsupportedContent)
    ));
    assert!(matches!(
        extract(
            b"<title>App</title><script>render()</script>",
            media("text/html").unwrap(),
            url.clone()
        ),
        Err(PageError::NoReadableText)
    ));
    let page = extract(
        "дані ".repeat(3000).as_bytes(),
        media("text/plain").unwrap(),
        url,
    )
    .unwrap();
    assert!(page.excerpt.ends_with('…'));
    assert!(page.excerpt.len() <= 1203);
}

#[test]
fn model_redacts_contacts_without_losing_dates_prices_or_tools() {
    let source = "Review v1.2.3 Node.js and data.csv by 2099-12-20. Use C++17 2099-12-21. Budget 32.50 CCD. Contact somebody@case.study or @engineer. See case.work.org/v1/test.";
    let minimized = crate::model::prompt_text(source);
    assert!(minimized.contains(
        "v1.2.3 Node.js and data.csv by 2099-12-20. Use C++17 2099-12-21. Budget 32.50 CCD."
    ));
    for reference in ["somebody", "case.study", "engineer", "work.org", "v1/test"] {
        assert!(!minimized.contains(reference), "{minimized}");
    }
}

#[tokio::test]
async fn follows_bounded_redirects_and_checks_the_response_without_a_network() {
    let start = normalize("https://example.com/start").unwrap();
    let checked = read_page(start.clone(), async |url| {
        let builder = axum::http::Response::builder();
        let response = match url.path() {
            "/start" => builder
                .status(302)
                .header(header::LOCATION, "/final")
                .body(""),
            "/final" => builder
                .status(200)
                .header(header::CONTENT_TYPE, "text/html")
                .body("<article>Observed page text.</article>"),
            _ => unreachable!(),
        };
        Ok(Response::from(response.unwrap()))
    })
    .await
    .unwrap();
    assert_eq!(checked.final_url, "https://example.com/final");
    assert_eq!(checked.excerpt, "Observed page text.");

    let count = std::cell::Cell::new(0);
    let result = read_page(start.clone(), async |_| {
        count.set(count.get() + 1);
        Ok(Response::from(
            axum::http::Response::builder()
                .status(307)
                .header(header::LOCATION, format!("/{}", count.get()))
                .body("")
                .unwrap(),
        ))
    })
    .await;
    assert!(matches!(result, Err(PageError::Unavailable)));
    assert_eq!(count.get(), MAX_REDIRECTS + 1);

    let count = std::cell::Cell::new(0);
    let result = read_page(start, async |_| {
        count.set(count.get() + 1);
        Ok(Response::from(
            axum::http::Response::builder()
                .status(301)
                .header(header::LOCATION, "https://169.254.169.254/")
                .body("")
                .unwrap(),
        ))
    })
    .await;
    assert!(matches!(result, Err(PageError::InvalidUrl)));
    assert_eq!(count.get(), 1);
}

#[tokio::test]
async fn rejects_large_or_encoded_bodies_and_non_public_urls() {
    let response = |body: Vec<u8>, encoding: &str| {
        Response::from(
            axum::http::Response::builder()
                .header(header::CONTENT_ENCODING, encoding)
                .body(body)
                .unwrap(),
        )
    };
    assert_eq!(
        read_body(response(vec![0u8; MAX_BODY_BYTES + 1], "identity")).await,
        Err(PageError::UnsupportedContent)
    );
    assert_eq!(
        read_body(response(vec![1, 2, 3], "gzip")).await,
        Err(PageError::UnsupportedContent)
    );
    assert_eq!(
        read_body(response(b"case".to_vec(), "identity"))
            .await
            .unwrap(),
        b"case"
    );
    let url = Url::parse("https://127.0.0.1/").unwrap();
    assert!(matches!(fetch(&url).await, Err(PageError::InvalidUrl)));
}

#[test]
fn prefers_the_first_semantic_heading_to_legacy_visual_headings() {
    let origin = normalize("https://example.com/doc").unwrap();
    let title = |html: &str| {
        extract(html.as_bytes(), media("text/html").unwrap(), origin.clone())
            .unwrap()
            .title
    };
    assert_eq!(title("<span class='h1'>Legacy</span><span role='heading' aria-level='2'>Section</span><div role='heading' aria-level='1'>Project <b>status</b></div><h1>Appendix</h1>"),"Project status");
    assert_eq!(title("<pre><span class='document h1'>Common Format and MIME Type for Comma-Separated Values (CSV) Files</span></pre>"),"Common Format and MIME Type for Comma-Separated Values (CSV) Files");
    assert_eq!(
        title("<title>Official title</title><main><h1>Different heading</h1></main>"),
        "Official title"
    );
    assert_eq!(
        title("<article>The source supplies no heading.</article>"),
        ""
    );
}

#[test]
fn plain_text_title_uses_the_first_nonblank_line() {
    let origin = normalize("https://example.com/file.txt").unwrap();
    let page = extract(
        b"\n   \n   Project status report\nDetails of the work.",
        media("text/plain").unwrap(),
        origin,
    )
    .unwrap();
    assert_eq!(page.title, "Project status report");
    assert_eq!(page.excerpt, "Project status report Details of the work.");
}
