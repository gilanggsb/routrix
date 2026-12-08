# Routrix

## Development

Install frontend dependencies and browser support once:

```sh
cd frontend/web
npm install
npx playwright install chromium
```

Run the frontend development server:

```sh
cd frontend/web
npm run dev
```

Build the static frontend and run the production Rust server on `127.0.0.1:20127`:

```sh
cd frontend/web && npm run build
cd ../..
cargo run --release -p server
```

Run validation and the production-server end-to-end test:

```sh
cargo fmt --check
cargo check --workspace
cargo test --workspace
cd frontend/web
npm run check
npm run build
npm run test:e2e
```
