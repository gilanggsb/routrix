Intentionally empty. `.cargo/config.toml` points `ORT_LIB_LOCATION` here so that ort-sys does
not download ONNX Runtime at build time. Nothing is linked from this directory: the engine
loads the pinned runtime library at run time (`load-dynamic`).
