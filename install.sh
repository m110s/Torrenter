#!/bin/bash

# Torrenter Installation Script - Fixed Config Location
set -e

# Colors for output
RED='\033[0;31m'
GREEN='\033[0;32m'
BLUE='\033[0;34m'
YELLOW='\033[1;33m'
NC='\033[0m' # No Color

# App info
APP_NAME="torrenter"
APP_ID="com.example.torrenter"
APP_DISPLAY_NAME="Torrenter"
BINARY_NAME="torrenter"

echo -e "${BLUE}🚀 Installing Torrenter...${NC}"

# Get the original user info when running with sudo
if [[ -n "$SUDO_USER" ]]; then
    ORIGINAL_USER="$SUDO_USER"
    ORIGINAL_HOME=$(getent passwd "$SUDO_USER" | cut -d: -f6)
else
    ORIGINAL_USER="$USER"
    ORIGINAL_HOME="$HOME"
fi

# Check if running as root for system installation
if [[ $EUID -eq 0 ]]; then
    echo -e "${YELLOW}⚠️  Running as root - installing system-wide${NC}"
    echo -e "${BLUE}👤 Original user: $ORIGINAL_USER${NC}"
    USER_INSTALL=false
    INSTALL_DIR="/usr/local/bin"
    DESKTOP_DIR="/usr/share/applications"
    ICON_DIR="/usr/share/icons/hicolor"
    # Config goes to original user's home, not root's
    CONFIG_DIR="$ORIGINAL_HOME/.config/torrenter"
else
    echo -e "${BLUE}📁 Installing for current user${NC}"
    USER_INSTALL=true
    INSTALL_DIR="$HOME/.local/bin"
    DESKTOP_DIR="$HOME/.local/share/applications"
    ICON_DIR="$HOME/.local/share/icons/hicolor"
    CONFIG_DIR="$HOME/.config/torrenter"
fi

# Create directories
echo -e "${BLUE}📂 Creating directories...${NC}"
mkdir -p "$INSTALL_DIR"
mkdir -p "$DESKTOP_DIR"
mkdir -p "$ICON_DIR/48x48/apps"
mkdir -p "$ICON_DIR/64x64/apps"
mkdir -p "$ICON_DIR/128x128/apps"
mkdir -p "$ICON_DIR/256x256/apps"
mkdir -p "$ICON_DIR/scalable/apps"
mkdir -p "$ICON_DIR/scalable/actions"

# Create config directory with proper ownership
if [[ $EUID -eq 0 ]] && [[ -n "$SUDO_USER" ]]; then
    # Running as root with sudo - create config dir for original user
    sudo -u "$ORIGINAL_USER" mkdir -p "$CONFIG_DIR"
else
    # Running as normal user
    mkdir -p "$CONFIG_DIR"
fi

# Build the application
echo -e "${BLUE}🔨 Building Torrenter...${NC}"
if [[ $EUID -eq 0 ]] && [[ -n "$SUDO_USER" ]]; then
    # Build as original user to avoid permission issues
    echo -e "${BLUE}👤 Building as user: $ORIGINAL_USER${NC}"
    sudo -u "$ORIGINAL_USER" cargo build --release
else
    cargo build --release
fi

if [ ! -f "target/release/$BINARY_NAME" ]; then
    echo -e "${RED}❌ Build failed - binary not found!${NC}"
    exit 1
fi

# Install binary
echo -e "${BLUE}📦 Installing binary...${NC}"
cp "target/release/$BINARY_NAME" "$INSTALL_DIR/$APP_NAME"
chmod +x "$INSTALL_DIR/$APP_NAME"

# Install icons
echo -e "${BLUE}🎨 Installing icons...${NC}"

# Install custom symbolic icons (filter dugme) u standardni hicolor folder
if [ -f "icons/hicolor/scalable/actions/nautilus-search-filters-symbolic.svg" ]; then
    mkdir -p "$ICON_DIR/scalable/actions"
    cp "icons/hicolor/scalable/actions/nautilus-search-filters-symbolic.svg" "$ICON_DIR/scalable/actions/nautilus-search-filters-symbolic.svg"
fi

# Look for icon in the project directory first
ICON_FILE=""
if [ -f "torrenter-icon.svg" ]; then
    ICON_FILE="torrenter-icon.svg"
elif [ -f "torrenter.svg" ]; then
    ICON_FILE="torrenter.svg"
elif [ -f "icons/torrenter.svg" ]; then
    ICON_FILE="icons/torrenter.svg"
elif [ -f "icon.svg" ]; then
    ICON_FILE="icon.svg"
fi

if [ -n "$ICON_FILE" ]; then
    echo -e "${GREEN}📁 Found icon file: $ICON_FILE${NC}"
    # Install SVG (scalable)
    cp "$ICON_FILE" "$ICON_DIR/scalable/apps/$APP_ID.svg"

    # Generate PNG icons if rsvg-convert is available
    if command -v rsvg-convert &> /dev/null; then
        echo -e "${BLUE}📐 Generating PNG icons...${NC}"
        rsvg-convert -w 48 -h 48 "$ICON_FILE" > "$ICON_DIR/48x48/apps/$APP_ID.png"
        rsvg-convert -w 64 -h 64 "$ICON_FILE" > "$ICON_DIR/64x64/apps/$APP_ID.png"
        rsvg-convert -w 128 -h 128 "$ICON_FILE" > "$ICON_DIR/128x128/apps/$APP_ID.png"
        rsvg-convert -w 256 -h 256 "$ICON_FILE" > "$ICON_DIR/256x256/apps/$APP_ID.png"
    else
        echo -e "${YELLOW}⚠️  rsvg-convert not found, only SVG icon installed${NC}"
    fi
else
    echo -e "${YELLOW}⚠️  No icon file found, creating temporary icon...${NC}"
    mkdir -p icons
    cat > "icons/torrenter.svg" << 'EOF'
<?xml version="1.0" encoding="UTF-8"?>
<svg width="48" height="48" viewBox="0 0 48 48" xmlns="http://www.w3.org/2000/svg">
  <defs>
    <linearGradient id="grad" x1="0%" y1="0%" x2="100%" y2="100%">
      <stop offset="0%" style="stop-color:#3584e4;stop-opacity:1" />
      <stop offset="100%" style="stop-color:#1c71d8;stop-opacity:1" />
    </linearGradient>
  </defs>
  <!-- Background circle -->
  <circle cx="24" cy="24" r="20" fill="url(#grad)" stroke="#1a5fb4" stroke-width="2"/>

  <!-- Download arrow -->
  <path d="M18 16 L18 26 L15 26 L24 35 L33 26 L30 26 L30 16 Z" fill="white"/>

  <!-- Upload arrow -->
  <path d="M12 30 L12 20 L9 20 L18 11 L27 20 L24 20 L24 30 Z" fill="white" opacity="0.7"/>

  <!-- P2P nodes -->
  <circle cx="38" cy="12" r="3" fill="#26d0ce"/>
  <circle cx="10" cy="38" r="3" fill="#26d0ce"/>
  <circle cx="38" cy="38" r="3" fill="#26d0ce"/>

  <!-- Connection lines -->
  <line x1="35" y1="15" x2="27" y2="21" stroke="#26d0ce" stroke-width="2" opacity="0.6"/>
  <line x1="13" y1="35" x2="21" y2="27" stroke="#26d0ce" stroke-width="2" opacity="0.6"/>
  <line x1="35" y1="35" x2="27" y2="27" stroke="#26d0ce" stroke-width="2" opacity="0.6"/>
</svg>
EOF

    # Use the temporary icon
    cp "icons/torrenter.svg" "$ICON_DIR/scalable/apps/$APP_ID.svg"

    # Generate PNG icons if rsvg-convert is available
    if command -v rsvg-convert &> /dev/null; then
        echo -e "${BLUE}📐 Generating PNG icons...${NC}"
        rsvg-convert -w 48 -h 48 "icons/torrenter.svg" > "$ICON_DIR/48x48/apps/$APP_ID.png"
        rsvg-convert -w 64 -h 64 "icons/torrenter.svg" > "$ICON_DIR/64x64/apps/$APP_ID.png"
        rsvg-convert -w 128 -h 128 "icons/torrenter.svg" > "$ICON_DIR/128x128/apps/$APP_ID.png"
        rsvg-convert -w 256 -h 256 "icons/torrenter.svg" > "$ICON_DIR/256x256/apps/$APP_ID.png"
    else
        echo -e "${YELLOW}⚠️  rsvg-convert not found, only SVG icon installed${NC}"
    fi
fi

# Create .desktop file
echo -e "${BLUE}🖥️  Creating desktop entry...${NC}"
cat > "$DESKTOP_DIR/$APP_ID.desktop" << EOF
[Desktop Entry]
Version=1.0
Type=Application
Name=Torrenter
Comment=GTK4 BitTorrent client powered by Transmission
Icon=$APP_ID
Exec=$INSTALL_DIR/$APP_NAME %U
Terminal=false
Categories=Network;FileTransfer;P2P;GTK;
MimeType=application/x-bittorrent;x-scheme-handler/magnet;
Keywords=torrent;download;p2p;bittorrent;transmission;
StartupNotify=true
EOF

# Make desktop file executable
chmod 644 "$DESKTOP_DIR/$APP_ID.desktop"

# Validate desktop file if possible
if command -v desktop-file-validate &> /dev/null; then
    if desktop-file-validate "$DESKTOP_DIR/$APP_ID.desktop"; then
        echo -e "${GREEN}✅ Desktop file validated${NC}"
    else
        echo -e "${RED}❌ Desktop file validation failed${NC}"
    fi
fi

# Update desktop database
echo -e "${BLUE}🔄 Updating desktop database...${NC}"
if [ "$USER_INSTALL" = true ]; then
    if command -v update-desktop-database &> /dev/null; then
        update-desktop-database "$HOME/.local/share/applications" 2>/dev/null || true
    fi
    if command -v gtk-update-icon-cache &> /dev/null; then
        gtk-update-icon-cache "$HOME/.local/share/icons/hicolor" 2>/dev/null || true
    fi
else
    if command -v update-desktop-database &> /dev/null; then
        update-desktop-database "/usr/share/applications" 2>/dev/null || true
    fi
    if command -v gtk-update-icon-cache &> /dev/null; then
        gtk-update-icon-cache "/usr/share/icons/hicolor" 2>/dev/null || true
    fi
fi

# Register MIME type handlers
echo -e "${BLUE}🔗 Registering MIME type handlers...${NC}"
if [ "$USER_INSTALL" = true ]; then
    # Register as handler for magnet links
    if command -v xdg-mime &> /dev/null; then
        xdg-mime default "$APP_ID.desktop" x-scheme-handler/magnet 2>/dev/null || true
        echo -e "${GREEN}✅ Registered as magnet link handler${NC}"
    fi

    # Register as handler for .torrent files
    if command -v xdg-mime &> /dev/null; then
        xdg-mime default "$APP_ID.desktop" application/x-bittorrent 2>/dev/null || true
        echo -e "${GREEN}✅ Registered as .torrent file handler${NC}"
    fi
else
    echo -e "${YELLOW}⚠️  System-wide MIME handler registration requires user-level setup${NC}"
    echo -e "${YELLOW}   Each user can run: xdg-mime default $APP_ID.desktop x-scheme-handler/magnet${NC}"
    echo -e "${YELLOW}                      xdg-mime default $APP_ID.desktop application/x-bittorrent${NC}"
fi

# Add to PATH if user install and not already there
if [ "$USER_INSTALL" = true ]; then
    if [[ ":$PATH:" != *":$HOME/.local/bin:"* ]]; then
        echo -e "${YELLOW}📝 Adding ~/.local/bin to PATH in ~/.bashrc${NC}"
        echo 'export PATH="$HOME/.local/bin:$PATH"' >> "$HOME/.bashrc"
        echo -e "${YELLOW}🔄 Please run: source ~/.bashrc or restart your terminal${NC}"
    fi
fi

# Success message
echo -e "${GREEN}✅ Torrenter installed successfully!${NC}"
echo ""
echo -e "${BLUE}📍 Installation details:${NC}"
echo -e "   Binary: ${YELLOW}$INSTALL_DIR/$APP_NAME${NC}"
echo -e "   Desktop: ${YELLOW}$DESKTOP_DIR/$APP_ID.desktop${NC}"
echo -e "   Icons: ${YELLOW}$ICON_DIR/*/apps/$APP_ID.*${NC}"
echo -e "   Config: ${YELLOW}$CONFIG_DIR${NC}"
if [[ $EUID -eq 0 ]] && [[ -n "$SUDO_USER" ]]; then
    echo -e "   ${GREEN}✅ Config will be created in user's home directory${NC}"
fi
echo ""
echo -e "${GREEN}🚀 You can now launch Torrenter from:${NC}"
echo -e "   • Application menu"
echo -e "   • Command line: ${YELLOW}$APP_NAME${NC}"
echo -e "   • Activities overview"
echo -e "   • Clicking on magnet links (registered handler)"
echo -e "   • Opening .torrent files (registered handler)"
echo ""
echo -e "${BLUE}💡 To uninstall, run: ./uninstall.sh with same privileges${NC}"
