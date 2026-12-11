#!/usr/bin/env python3
"""Zero-dependency packager that builds a standard .vsix archive from editors/vscode/."""

import json
import xml.sax.saxutils as sax
import zipfile
from pathlib import Path

EXT_DIR = Path(__file__).resolve().parent
PKG = json.loads((EXT_DIR / "package.json").read_text(encoding="utf-8"))

PUBLISHER = PKG["publisher"]
NAME = PKG["name"]
VERSION = PKG["version"]
DISPLAY_NAME = PKG.get("displayName", NAME)
DESCRIPTION = PKG.get("description", "")
ENGINE_VSCODE = PKG.get("engines", {}).get("vscode", "^1.75.0")

CONTENT_TYPES_XML = """<?xml version="1.0" encoding="utf-8"?>
<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types">
  <Default Extension=".json" ContentType="application/json" />
  <Default Extension=".js" ContentType="application/javascript" />
  <Default Extension=".md" ContentType="text/markdown" />
  <Default Extension=".vsixmanifest" ContentType="text/xml" />
</Types>
"""

VSIX_MANIFEST = f"""<?xml version="1.0" encoding="utf-8"?>
<PackageManifest Version="2.0.0" xmlns="http://schemas.microsoft.com/developer/vsx-schema/2011" xmlns:d="http://schemas.microsoft.com/developer/vsx-schema-design/2011">
  <Metadata>
    <Identity Language="en-US" Id="{sax.escape(NAME)}" Version="{sax.escape(VERSION)}" Publisher="{sax.escape(PUBLISHER)}" />
    <DisplayName>{sax.escape(DISPLAY_NAME)}</DisplayName>
    <Description xml:space="preserve">{sax.escape(DESCRIPTION)}</Description>
    <Tags>transrcpt,toml,transpiler,lsp,autocomplete</Tags>
    <Categories>Programming Languages,Linters,Formatters</Categories>
    <Properties>
      <Property Id="Microsoft.VisualStudio.Code.Engine" Value="{sax.escape(ENGINE_VSCODE)}" />
    </Properties>
  </Metadata>
  <Installation>
    <InstallationTarget Id="Microsoft.VisualStudio.Code" />
  </Installation>
  <Dependencies />
  <Assets>
    <Asset Type="Microsoft.VisualStudio.Code.Manifest" Path="extension/package.json" Addressable="true" />
    <Asset Type="Microsoft.VisualStudio.Services.Content.Details" Path="extension/README.md" Addressable="true" />
  </Assets>
</PackageManifest>
"""

FILES = [
    "package.json",
    "README.md",
    "extension.js",
    "language-configuration.json",
    "syntaxes/pyrs.tmLanguage.json",
]

out_vsix = EXT_DIR / f"{NAME}-{VERSION}.vsix"
with zipfile.ZipFile(out_vsix, "w", compression=zipfile.ZIP_DEFLATED) as zf:
    zf.writestr("[Content_Types].xml", CONTENT_TYPES_XML)
    zf.writestr("extension.vsixmanifest", VSIX_MANIFEST)
    for rel in FILES:
        zf.write(EXT_DIR / rel, arcname=f"extension/{rel}")

print(f"Built {out_vsix}")
