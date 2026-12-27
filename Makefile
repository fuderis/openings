# Application metadata extracted from Cargo.toml
CARGO_TOML    := Cargo.toml
APP_NAME      := $(shell awk -F'"' '/^name[[:space:]]*=[[:space:]]*"/ { print $$2; exit }' $(CARGO_TOML))
COMMENT       := $(shell awk -F'"' '/^description[[:space:]]*=[[:space:]]*"/ { print $$2; exit }' $(CARGO_TOML))

# Convert kebab-case/snake_case package name to Title Case (e.g. "chess-trainer" -> "Chess Trainer")
DISPLAY_NAME  := $(shell printf '%s' "$(APP_NAME)" | awk '{ \
	gsub(/[-_]+/, " "); \
	n = split($$0, words, " "); \
	out = ""; \
	for (i = 1; i <= n; i++) { \
		w = words[i]; \
		out = out (i > 1 ? " " : "") toupper(substr(w, 1, 1)) substr(w, 2); \
	} \
	print out; \
}')

# Installation paths
BIN_DIR       := $(HOME)/.local/bin
DATA_DIR      := $(HOME)/.local/share/$(APP_NAME)
APPS_DIR      := $(HOME)/.local/share/applications
ICON_DIR      := $(HOME)/.local/share/icons/hicolor/scalable/apps

ICON_SRC      := assets/icon.svg
TARGET_BIN    := target/release/$(APP_NAME)

# Space-separated list of files and directories relative to the project root
DATA_FILES    := music

.PHONY: all build install uninstall clean meta

all: build

# Print parsed metadata for quick verification
meta:
	@echo "APP_NAME='$(APP_NAME)'"
	@echo "DISPLAY_NAME='$(DISPLAY_NAME)'"
	@echo "COMMENT='$(COMMENT)'"

# Build the release binary using Cargo
build:
	cargo build --release

# Install binary, desktop manifest, icon, and user data assets
install: build
	test -n "$(APP_NAME)"
	install -Dm755 "$(TARGET_BIN)" "$(BIN_DIR)/$(APP_NAME)"
	install -Dm644 "$(ICON_SRC)" "$(ICON_DIR)/$(APP_NAME).svg"
	mkdir -p "$(DATA_DIR)" "$(APPS_DIR)"
	@for item in $(DATA_FILES); do \
		if [ -e "$$item" ]; then \
			cp -r "$$item" "$(DATA_DIR)/"; \
		else \
			echo "Warning: data entry '$$item' not found, skipping" >&2; \
		fi; \
	done
	@printf '%s\n' \
		'[Desktop Entry]' \
		'Type=Application' \
		'Name=$(DISPLAY_NAME)' \
		'Comment=$(COMMENT)' \
		'Exec=$(BIN_DIR)/$(APP_NAME)' \
		'Icon=$(APP_NAME)' \
		'Terminal=false' \
		'Categories=Utility;' \
		> "$(APPS_DIR)/$(APP_NAME).desktop"
	@chmod 644 "$(APPS_DIR)/$(APP_NAME).desktop"
	@if command -v gtk-update-icon-cache >/dev/null 2>&1; then \
		gtk-update-icon-cache -f -t "$(HOME)/.local/share/icons/hicolor" >/dev/null 2>&1 || true; \
	fi
	@if command -v update-desktop-database >/dev/null 2>&1; then \
		update-desktop-database "$(APPS_DIR)" >/dev/null 2>&1 || true; \
	fi

# Remove installed binary, manifest, icon, and application data
uninstall:
	rm -f "$(BIN_DIR)/$(APP_NAME)"
	rm -f "$(APPS_DIR)/$(APP_NAME).desktop"
	rm -f "$(ICON_DIR)/$(APP_NAME).svg"
	rm -rf "$(DATA_DIR)"

# Remove Cargo build artifacts
clean:
	cargo clean
