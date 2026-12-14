S3_PORT     ?= 9000
# Local S3 fake by default; `make r2` replaces these from envmagic. Passed by name only, so secrets stay out of argv.
export S3DLL_TEST_ENDPOINT ?= http://localhost:$(S3_PORT)
export S3DLL_TEST_KEY      ?= testkey
export S3DLL_TEST_SECRET   ?= testsecret123
TARGET      := i686-pc-windows-msvc
OUT         := target/xwin/$(TARGET)/release
XWIN        := docker run --rm --network host -v $(CURDIR):/src -w /src \
                 -v s3dll-cargo:/usr/local/cargo/registry -v s3dll-xwin:/root/.cache/cargo-xwin \
                 -e XWIN_ARCH=x86 -e CARGO_TARGET_DIR=/src/target/xwin -e WINEDEBUG=-all -e LANG=C.UTF-8 \
                 -e S3DLL_TEST_ENDPOINT -e S3DLL_TEST_KEY -e S3DLL_TEST_SECRET -e S3DLL_TEST_BUCKET -e S3DLL_TEST_REGION \
                 s3dll-build
E2E         = $(XWIN) sh -c 'cd $(OUT) && cp examples/wine_e2e.exe . && wine wine_e2e.exe >e2e.log 2>&1; r=$$?; grep -v XDG_RUNTIME_DIR e2e.log; exit $$r'
CHOWN       := chown -R $(shell id -u):$(shell id -g) /src/target

.PHONY: ci lint test dll e2e r2 image s3-up s3-down dist

ci: lint test e2e

image:
	docker build -q -t s3dll-build docker >/dev/null

s3-up:
	@docker inspect s3dll-s3 >/dev/null 2>&1 || docker run -d --name s3dll-s3 -p $(S3_PORT):9000 \
	  -e RUSTFS_ACCESS_KEY=testkey -e RUSTFS_SECRET_KEY=testsecret123 rustfs/rustfs:latest /data >/dev/null
	@docker start s3dll-s3 >/dev/null
	@until curl -s -o /dev/null http://localhost:$(S3_PORT)/; do sleep 1; done

s3-down:
	docker rm -f s3dll-s3

lint: image
	cargo fmt --check
	cargo clippy --all-targets -q -- -D warnings
	$(XWIN) sh -c 'cargo xwin clippy --all-targets -q --target $(TARGET) -- -D warnings; r=$$?; $(CHOWN); exit $$r'

test: s3-up
	cargo test -q

dll: image
	$(XWIN) sh -c 'cargo xwin build -q --release --target $(TARGET) --examples --lib; r=$$?; $(CHOWN); exit $$r'

e2e: dll s3-up
	$(E2E)

# Integration and Wine tests against the R2 test bucket (R2_* values in envmagic). Empties that bucket.
r2: dll
	@eval "$$(command envmagic load)" && \
	export S3DLL_TEST_ENDPOINT="$$R2_ENDPOINT" S3DLL_TEST_BUCKET="$$R2_BUCKET" S3DLL_TEST_REGION=auto \
	  S3DLL_TEST_KEY="$$R2_RW_KEY" S3DLL_TEST_SECRET="$$R2_RW_SECRET" \
	  S3DLL_TEST_RO_KEY="$$R2_RO_KEY" S3DLL_TEST_RO_SECRET="$$R2_RO_SECRET" && \
	cargo test -q -- --test-threads=1 && $(E2E)

dist: dll
	mkdir -p dist && cp $(OUT)/s3dll.dll vfp/s3dll.prg vfp/USAGE.md dist/
