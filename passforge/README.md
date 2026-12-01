# Passforge

Standalone Apple Wallet asset generator. The Rust executable embeds the UI, fallback font and TLS trust roots; it does not need Node, a browser engine, external CSS, system fonts or OpenSSL at runtime. The UI uses local CSS rather than the Tailwind CDN so it remains fully functional offline.

## Run locally

```sh
cargo run --release --locked --manifest-path passforge/Cargo.toml
```

Open `http://127.0.0.1:3002`. Set `PASSFORGE_ADDR` to another socket address when needed. For a static Linux x86-64 binary, on a Linux host with Rust and a musl toolchain:

```sh
rustup target add x86_64-unknown-linux-musl
cargo build --release --locked --target x86_64-unknown-linux-musl --manifest-path passforge/Cargo.toml
```

Alternatively build and run the scratch container:

```sh
docker build -t passforge ./passforge
docker run --rm -p 127.0.0.1:3002:3002 passforge
```

Deploy separately from Vercel behind HTTPS at `https://api.sagan.dev/`, forwarding all paths to port 3002. Configure the reverse proxy for at least 25 MiB request bodies and appropriate timeouts; do not proxy uploads through a Vercel function. The existing site links to that address. No DNS, TLS, proxy or server deployment is performed by this repository.

For public deployment, apply proxy-level rate limits and connection limits. The application allows two concurrent processing/export jobs, limits input to 25 MiB including multipart overhead, and rejects raster images over 40 megapixels or 16,384 pixels per side. Public URL downloads reject private and special-use IP addresses, disable proxies and revalidate/pin DNS on every redirect. SVG external and embedded images are rejected to prevent filesystem access and unbounded nested image decoding. SVG text uses the bundled Open Sans fallback; convert text to paths for exact typography. Open Sans is licensed under the SIL Open Font License, included in `assets/OFL.txt`.

## API

`POST /api/process` accepts multipart fields `slot`, either `file` or `url`, and optional `fit`, `padding`, `remove_bg`, and `tolerance`. The response contains a random package `id`, the slot, and two `{scale,width,height,has_alpha,data}` PNG variants. Padding is per edge in `contain` mode. Background removal is a heuristic based on four corner colors; it may remove similarly colored foreground pixels.

`POST /api/export-zip` accepts `{"ids":["<package-id>", ...]}` for up to eight distinct slots and returns `apple-wallet-assets.zip`. PNGs are kept only in the process's memory, within a shared 128 MiB cache. Packages expire after 30 minutes and are removed by a periodic cleanup (within approximately one additional minute). Expired, restarted, or unavailable packages must be generated again. Run a single instance or configure sticky routing so all requests reach the same instance. Uploads and generated images are not written to disk.
