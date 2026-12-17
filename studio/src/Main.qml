import QtQuick
import QtQuick.Controls
import QtQuick.Controls.Material
import QtQuick.Layouts

ApplicationWindow {
    id: win
    width: 1280
    height: 820
    minimumWidth: 920
    minimumHeight: 580
    visible: true
    title: backend.currentSpecName.length > 0
           ? (backend.dirty ? backend.currentSpecName + " * — Transcrpt Studio" : backend.currentSpecName + " — Transcrpt Studio")
           : "Transcrpt Studio"
    color: theme.background

    Material.theme: theme.light ? Material.Light : Material.Dark
    Material.accent: theme.accent
    Material.background: theme.background
    Material.foreground: theme.foreground

    readonly property bool rightToLeft: Qt.application.layoutDirection === Qt.RightToLeft
    readonly property color surfaceColor: theme.colors.color0 !== undefined ? theme.colors.color0 : (theme.light ? "#eef1f6" : "#151822")
    readonly property color cardColor: theme.light ? "#ffffff" : "#1a1e2b"
    readonly property color borderColor: theme.colors.selection !== undefined ? theme.colors.selection : (theme.light ? "#cbd5e1" : "#2f3549")
    readonly property color mutedColor: theme.colors.color8 !== undefined ? theme.colors.color8 : Qt.alpha(theme.foreground, 0.58)
    readonly property color errorColor: theme.colors.color1 !== undefined ? theme.colors.color1 : "#f7768e"
    readonly property color warnColor: theme.colors.color3 !== undefined ? theme.colors.color3 : "#e0af68"
    readonly property color okColor: theme.colors.color2 !== undefined ? theme.colors.color2 : "#9ece6a"

    readonly property bool typing: sourceEditor.activeFocus || specEditor.activeFocus
                                   || newSpecDialog.opened || cloneDialog.opened || addRuleDialog.opened
                                   || help.opened || overflowMenu.opened
                                   || langNameField.activeFocus || langDescField.activeFocus
                                   || langFromField.activeFocus || langToField.activeFocus
                                   || langCommentsField.activeFocus
                                   || exprNameField.activeFocus || exprSourceField.activeFocus || exprTargetField.activeFocus
                                   || opSymField.activeFocus || opTplField.activeFocus
                                   || typeSrcField.activeFocus || typeTgtField.activeFocus
                                   || builtinNameField.activeFocus || builtinTplField.activeFocus
                                   || methodNameField.activeFocus || methodTplField.activeFocus

    Shortcut { sequence: "?"; enabled: !win.typing; onActivated: help.opened ? help.close() : help.open() }
    Shortcut { sequence: "Q"; enabled: !win.typing; onActivated: Qt.quit() }
    Shortcut { sequence: "Ctrl+1"; onActivated: backend.pageIndex = 0 }
    Shortcut { sequence: "Ctrl+2"; onActivated: backend.pageIndex = 1 }
    Shortcut { sequence: "Ctrl+S"; onActivated: backend.saveSpec() }
    Shortcut { sequence: "Ctrl+R"; onActivated: backend.runProgram() }
    Shortcut { sequence: "Ctrl+T"; onActivated: backend.runSpecTests() }
    Shortcut { sequence: "Ctrl+N"; onActivated: newSpecDialog.open() }
    Shortcut { sequence: "Ctrl+/"; onActivated: help.opened ? help.close() : help.open() }
    Shortcut { sequence: "F5"; onActivated: backend.refreshSpecs() }

    function syncOverviewFields() {
        const info = backend.languageInfo;
        langNameField.text = info.name !== undefined ? info.name : backend.currentSpecName;
        langNameField.cursorPosition = 0;
        langDescField.text = info.description !== undefined ? info.description : "";
        langDescField.cursorPosition = 0;
        langFromField.text = info.from !== undefined ? info.from : backend.sourceExt;
        langToField.text = info.to !== undefined ? info.to : backend.targetExt;
        langCommentsField.text = info.comments !== undefined ? info.comments : "#";

        const blk = info.blocks !== undefined ? info.blocks : "indent";
        const blkIdx = langBlocksCombo.model.indexOf(blk);
        langBlocksCombo.currentIndex = blkIdx >= 0 ? blkIdx : 0;

        const tgt = info.target !== undefined ? info.target : "rust";
        const tgtIdx = langTargetCombo.model.indexOf(tgt);
        langTargetCombo.currentIndex = tgtIdx >= 0 ? tgtIdx : 0;
    }

    Connections {
        target: backend
        function onVisualModelChanged() {
            win.syncOverviewFields();
        }
    }

    Item {
        anchors.fill: parent
        LayoutMirroring.enabled: win.rightToLeft
        LayoutMirroring.childrenInherit: true

        ColumnLayout {
            anchors.fill: parent
            spacing: 0

            // Top bar: Language picker, Playground/Builder switcher, primary actions
            Rectangle {
                Layout.fillWidth: true
                implicitHeight: 56
                color: win.surfaceColor

                RowLayout {
                    anchors.fill: parent
                    anchors.leftMargin: 16
                    anchors.rightMargin: 16
                    spacing: 10

                    Label {
                        text: "transcrpt"
                        font.pixelSize: 17
                        font.bold: true
                        color: theme.accent
                    }

                    ComboBox {
                        id: specSelector
                        objectName: "specSelector"
                        Layout.preferredWidth: 220
                        model: backend.specs
                        textRole: "name"
                        currentIndex: backend.currentSpecIndex
                        Material.roundedScale: theme.radius
                        displayText: {
                            const row = backend.specs[backend.currentSpecIndex];
                            if (!row)
                                return qsTr("Choose a language");
                            return row.name + "  " + row.sourceExt + " → " + row.targetExt;
                        }
                        delegate: ItemDelegate {
                            required property var modelData
                            required property int index
                            width: specSelector.width
                            text: modelData.name + " (" + modelData.sourceExt + " → " + modelData.targetExt + ")"
                            highlighted: specSelector.currentIndex === index
                        }
                        onActivated: idx => backend.selectSpec(idx)
                    }

                    Button {
                        id: newSpecButton
                        objectName: "newSpecButton"
                        text: qsTr("+ New")
                        Material.roundedScale: theme.radius
                        focusPolicy: Qt.NoFocus
                        onClicked: newSpecDialog.open()
                    }

                    Item { Layout.fillWidth: true }

                    // Primary 2-mode switch: Playground vs Language Builder
                    Rectangle {
                        color: theme.background
                        border.color: win.borderColor
                        border.width: 1
                        radius: theme.radius
                        implicitHeight: 38
                        implicitWidth: modeRow.implicitWidth + 6

                        RowLayout {
                            id: modeRow
                            anchors.centerIn: parent
                            spacing: 4

                            Button {
                                id: playgroundTabBtn
                                objectName: "playgroundTabBtn"
                                text: qsTr("Playground")
                                implicitHeight: 30
                                leftPadding: 14
                                rightPadding: 14
                                highlighted: backend.pageIndex === 0
                                Material.roundedScale: theme.radius
                                focusPolicy: Qt.NoFocus
                                onClicked: backend.pageIndex = 0
                                contentItem: Label {
                                    text: playgroundTabBtn.text
                                    font: playgroundTabBtn.font
                                    color: playgroundTabBtn.highlighted ? theme.accentForeground : theme.foreground
                                    horizontalAlignment: Text.AlignHCenter
                                    verticalAlignment: Text.AlignVCenter
                                }
                            }

                            Button {
                                id: builderTabBtn
                                objectName: "builderTabBtn"
                                text: qsTr("Language Builder")
                                implicitHeight: 30
                                leftPadding: 14
                                rightPadding: 14
                                highlighted: backend.pageIndex === 1
                                Material.roundedScale: theme.radius
                                focusPolicy: Qt.NoFocus
                                onClicked: backend.pageIndex = 1
                                contentItem: Label {
                                    text: builderTabBtn.text
                                    font: builderTabBtn.font
                                    color: builderTabBtn.highlighted ? theme.accentForeground : theme.foreground
                                    horizontalAlignment: Text.AlignHCenter
                                    verticalAlignment: Text.AlignVCenter
                                }
                            }
                        }
                    }

                    Item { Layout.fillWidth: true }

                    Button {
                        id: runButton
                        objectName: "runButton"
                        text: qsTr("Run")
                        highlighted: true
                        enabled: !backend.busy
                        Material.roundedScale: theme.radius
                        focusPolicy: Qt.NoFocus
                        onClicked: backend.runProgram()
                        contentItem: Label {
                            text: runButton.text
                            font: runButton.font
                            color: theme.accentForeground
                            horizontalAlignment: Text.AlignHCenter
                            verticalAlignment: Text.AlignVCenter
                        }
                    }

                    Button {
                        id: saveButton
                        objectName: "saveButton"
                        visible: backend.currentSpecEditable
                        text: backend.dirty ? qsTr("Save *") : qsTr("Save")
                        highlighted: backend.dirty
                        Material.roundedScale: theme.radius
                        focusPolicy: Qt.NoFocus
                        onClicked: backend.saveSpec()
                        contentItem: Label {
                            text: saveButton.text
                            font: saveButton.font
                            color: saveButton.highlighted ? theme.accentForeground : theme.foreground
                            horizontalAlignment: Text.AlignHCenter
                            verticalAlignment: Text.AlignVCenter
                        }
                    }

                    Button {
                        id: cloneQuickBtn
                        objectName: "cloneQuickBtn"
                        visible: !backend.currentSpecEditable && backend.currentSpecName.length > 0
                        text: qsTr("Clone to Edit")
                        Material.roundedScale: theme.radius
                        focusPolicy: Qt.NoFocus
                        onClicked: {
                            cloneNameField.text = backend.currentSpecName + "_custom";
                            cloneDialog.open();
                        }
                    }

                    Button {
                        id: overflowButton
                        objectName: "overflowButton"
                        text: qsTr("More")
                        Material.roundedScale: theme.radius
                        focusPolicy: Qt.NoFocus
                        onClicked: overflowMenu.open()

                        Menu {
                            id: overflowMenu
                            y: overflowButton.height

                            MenuItem {
                                text: qsTr("Clone Language…")
                                onTriggered: {
                                    cloneNameField.text = backend.currentSpecName.length > 0 ? backend.currentSpecName + "_custom" : "my_lang";
                                    cloneDialog.open();
                                }
                            }
                            MenuItem {
                                text: qsTr("Run Spec Tests")
                                onTriggered: backend.runSpecTests()
                            }
                            MenuItem {
                                text: qsTr("Auto-Fix Issues")
                                onTriggered: backend.fixCurrentSpec()
                            }
                            MenuItem {
                                text: backend.currentSpecIsDefault ? qsTr("Already Default for Extension") : qsTr("Set as Default")
                                enabled: backend.currentSpecName.length > 0 && !backend.currentSpecIsDefault
                                onTriggered: backend.useCurrentSpecAsDefault()
                            }
                            MenuSeparator {}
                            MenuItem {
                                text: qsTr("Open Documentation")
                                onTriggered: backend.openDocs()
                            }
                            MenuItem {
                                text: qsTr("Keyboard Shortcuts")
                                onTriggered: help.open()
                            }
                        }
                    }
                }
            }

            Rectangle {
                Layout.fillWidth: true
                implicitHeight: 1
                color: win.borderColor
            }

            // Main area: Page 0 = Playground, Page 1 = Language Builder
            StackLayout {
                Layout.fillWidth: true
                Layout.fillHeight: true
                currentIndex: backend.pageIndex

                // ── PAGE 0: PLAYGROUND ───────────────────────────────────────
                Item {
                    SplitView {
                        anchors.fill: parent
                        anchors.margins: 16
                        orientation: Qt.Horizontal

                        // Left pane: Sample Code
                        Item {
                            SplitView.preferredWidth: 540
                            SplitView.minimumWidth: 280

                            ColumnLayout {
                                anchors.fill: parent
                                anchors.rightMargin: 8
                                spacing: 10

                                RowLayout {
                                    Layout.fillWidth: true
                                    spacing: 8

                                    Label {
                                        text: qsTr("Your Language")
                                        font.pixelSize: 15
                                        font.bold: true
                                    }

                                    Rectangle {
                                        visible: backend.sourceExt.length > 0
                                        color: win.surfaceColor
                                        border.color: win.borderColor
                                        border.width: 1
                                        radius: 6
                                        implicitWidth: srcExtLabel.implicitWidth + 14
                                        implicitHeight: 22

                                        Label {
                                            id: srcExtLabel
                                            anchors.centerIn: parent
                                            text: backend.sourceExt
                                            color: theme.accent
                                            font.family: "monospace"
                                            font.pixelSize: 12
                                            font.bold: true
                                        }
                                    }

                                    Label {
                                        Layout.fillWidth: true
                                        text: qsTr("Edit sample code to see live output")
                                        color: win.mutedColor
                                        font.pixelSize: 12
                                        elide: Text.ElideRight
                                    }
                                }

                                Rectangle {
                                    Layout.fillWidth: true
                                    Layout.fillHeight: true
                                    color: win.surfaceColor
                                    border.color: sourceEditor.activeFocus ? theme.accent : win.borderColor
                                    border.width: 1
                                    radius: theme.radius
                                    clip: true

                                    ScrollView {
                                        anchors.fill: parent
                                        anchors.margins: 2
                                        clip: true

                                        TextArea {
                                            id: sourceEditor
                                            objectName: "sourceEditor"
                                            padding: 12
                                            text: backend.sampleSource
                                            font.family: "monospace"
                                            font.pixelSize: 14
                                            wrapMode: TextEdit.NoWrap
                                            selectByMouse: true
                                            background: Item {}
                                            Component.onCompleted: backend.attachHighlighter(sourceEditor.textDocument, "code")
                                            onTextChanged: {
                                                if (text !== backend.sampleSource)
                                                    backend.sampleSource = text;
                                            }
                                        }
                                    }
                                }
                            }
                        }

                        // Right pane: Generated Code / Run Output / Inspectors
                        Item {
                            SplitView.preferredWidth: 700
                            SplitView.minimumWidth: 340

                            ColumnLayout {
                                anchors.fill: parent
                                anchors.leftMargin: 8
                                spacing: 10

                                RowLayout {
                                    Layout.fillWidth: true
                                    spacing: 6

                                    Repeater {
                                        model: [
                                            { idx: 0, label: qsTr("Generated Code") },
                                            { idx: 4, label: qsTr("Run Output") },
                                            { idx: 1, label: qsTr("AST") },
                                            { idx: 2, label: qsTr("Tokens") },
                                            { idx: 3, label: qsTr("Lint") }
                                        ]
                                        delegate: Button {
                                            id: viewTabBtn
                                            required property var modelData
                                            text: modelData.label
                                            implicitHeight: 32
                                            leftPadding: 12
                                            rightPadding: 12
                                            highlighted: backend.viewMode === modelData.idx
                                            Material.roundedScale: theme.radius
                                            focusPolicy: Qt.NoFocus
                                            onClicked: backend.viewMode = modelData.idx
                                            contentItem: Label {
                                                text: viewTabBtn.text
                                                font: viewTabBtn.font
                                                color: viewTabBtn.highlighted ? theme.accentForeground : theme.foreground
                                                horizontalAlignment: Text.AlignHCenter
                                                verticalAlignment: Text.AlignVCenter
                                            }
                                        }
                                    }

                                    Item { Layout.fillWidth: true }

                                    CheckBox {
                                        id: hidePreludeBox
                                        objectName: "hidePreludeBox"
                                        visible: backend.viewMode === 0
                                        checked: backend.hidePrelude
                                        text: qsTr("Hide prelude")
                                        focusPolicy: Qt.NoFocus
                                        onToggled: backend.hidePrelude = checked
                                    }
                                }

                                Rectangle {
                                    Layout.fillWidth: true
                                    Layout.fillHeight: true
                                    color: win.surfaceColor
                                    border.color: win.borderColor
                                    border.width: 1
                                    radius: theme.radius
                                    clip: true

                                    ScrollView {
                                        anchors.fill: parent
                                        anchors.margins: 2
                                        clip: true

                                        TextArea {
                                            id: outputViewer
                                            objectName: "outputViewer"
                                            padding: 12
                                            readOnly: true
                                            selectByMouse: true
                                            font.family: "monospace"
                                            font.pixelSize: 13
                                            wrapMode: TextEdit.NoWrap
                                            background: Item {}
                                            Component.onCompleted: backend.attachHighlighter(outputViewer.textDocument, "code")
                                            text: backend.viewMode === 4 ? backend.runOutput : backend.previewOutput
                                        }
                                    }

                                    Label {
                                        anchors.centerIn: parent
                                        visible: backend.viewMode === 4 && backend.runOutput.length === 0
                                        text: qsTr("Click Run (Ctrl+R) to compile and execute your sample code.")
                                        color: win.mutedColor
                                        font.pixelSize: 14
                                    }
                                }
                            }
                        }
                    }
                }

                // ── PAGE 1: LANGUAGE BUILDER ─────────────────────────────────
                Item {
                    RowLayout {
                        anchors.fill: parent
                        spacing: 0

                        // Left Navigation Rail
                        Rectangle {
                            Layout.fillHeight: true
                            Layout.preferredWidth: 220
                            color: win.surfaceColor

                            ColumnLayout {
                                anchors.fill: parent
                                anchors.margins: 12
                                spacing: 6

                                Label {
                                    text: qsTr("LANGUAGE PARTS")
                                    color: win.mutedColor
                                    font.pixelSize: 11
                                    font.bold: true
                                    Layout.leftMargin: 8
                                    Layout.bottomMargin: 4
                                }

                                Repeater {
                                    model: [
                                        { idx: 0, label: qsTr("Overview") },
                                        { idx: 1, label: qsTr("Syntax Rules"), count: backend.syntaxRules.length },
                                        { idx: 2, label: qsTr("Expressions"), count: backend.expressionRules.length },
                                        { idx: 3, label: qsTr("Operators"), count: backend.operatorMappings.length },
                                        { idx: 4, label: qsTr("Types"), count: backend.typeMappings.length },
                                        { idx: 5, label: qsTr("Builtins & Methods"), count: backend.builtinMappings.length + backend.methodMappings.length },
                                        { idx: 6, label: qsTr("Raw TOML") }
                                    ]
                                    delegate: Button {
                                        id: railBtn
                                        required property var modelData
                                        Layout.fillWidth: true
                                        implicitHeight: 38
                                        highlighted: backend.builderSection === modelData.idx
                                        Material.roundedScale: theme.radius
                                        focusPolicy: Qt.NoFocus
                                        onClicked: backend.builderSection = modelData.idx
                                        contentItem: RowLayout {
                                            spacing: 8
                                            Label {
                                                Layout.fillWidth: true
                                                Layout.leftMargin: 6
                                                text: railBtn.modelData.label
                                                color: railBtn.highlighted ? theme.accentForeground : theme.foreground
                                                font.bold: railBtn.highlighted
                                            }
                                            Label {
                                                visible: railBtn.modelData.count !== undefined
                                                Layout.rightMargin: 6
                                                text: railBtn.modelData.count !== undefined ? railBtn.modelData.count : ""
                                                color: railBtn.highlighted ? theme.accentForeground : win.mutedColor
                                                font.pixelSize: 12
                                            }
                                        }
                                    }
                                }

                                Item { Layout.fillHeight: true }
                            }
                        }

                        Rectangle {
                            Layout.fillHeight: true
                            implicitWidth: 1
                            color: win.borderColor
                        }

                        // Right Builder Content
                        ColumnLayout {
                            Layout.fillWidth: true
                            Layout.fillHeight: true
                            spacing: 0

                            // Read-only warning banner for bundled specs
                            Rectangle {
                                Layout.fillWidth: true
                                visible: !backend.currentSpecEditable && backend.currentSpecName.length > 0
                                implicitHeight: 44
                                color: Qt.alpha(theme.accent, 0.12)

                                RowLayout {
                                    anchors.fill: parent
                                    anchors.leftMargin: 20
                                    anchors.rightMargin: 20
                                    spacing: 12

                                    Label {
                                        Layout.fillWidth: true
                                        text: qsTr("This built-in language is read-only. Clone it to customize and save your own version.")
                                        font.pixelSize: 13
                                        elide: Text.ElideRight
                                    }

                                    Button {
                                        text: qsTr("Clone to Edit")
                                        Material.roundedScale: theme.radius
                                        focusPolicy: Qt.NoFocus
                                        onClicked: {
                                            cloneNameField.text = backend.currentSpecName + "_custom";
                                            cloneDialog.open();
                                        }
                                    }
                                }
                            }

                            StackLayout {
                                Layout.fillWidth: true
                                Layout.fillHeight: true
                                currentIndex: backend.builderSection

                                // SECTION 0: OVERVIEW
                                Item {
                                    ScrollView {
                                        anchors.fill: parent
                                        anchors.margins: 24
                                        clip: true

                                        ColumnLayout {
                                            width: 560
                                            spacing: 14

                                            Label {
                                                text: qsTr("Language Overview")
                                                font.pixelSize: 20
                                                font.bold: true
                                            }
                                            Label {
                                                text: qsTr("Configure extensions, block style, comments, and compilation target.")
                                                color: win.mutedColor
                                                font.pixelSize: 13
                                            }

                                            GridLayout {
                                                Layout.fillWidth: true
                                                columns: 2
                                                columnSpacing: 14
                                                rowSpacing: 12

                                                Label { text: qsTr("Name") }
                                                TextField {
                                                    id: langNameField
                                                    Layout.fillWidth: true
                                                    enabled: backend.currentSpecEditable
                                                    Material.roundedScale: theme.radius
                                                }

                                                Label { text: qsTr("Description") }
                                                TextField {
                                                    id: langDescField
                                                    Layout.fillWidth: true
                                                    enabled: backend.currentSpecEditable
                                                    Material.roundedScale: theme.radius
                                                }

                                                Label { text: qsTr("Source Extension") }
                                                TextField {
                                                    id: langFromField
                                                    Layout.fillWidth: true
                                                    enabled: backend.currentSpecEditable
                                                    Material.roundedScale: theme.radius
                                                }

                                                Label { text: qsTr("Target Extension") }
                                                TextField {
                                                    id: langToField
                                                    Layout.fillWidth: true
                                                    enabled: backend.currentSpecEditable
                                                    Material.roundedScale: theme.radius
                                                }

                                                Label { text: qsTr("Block Style") }
                                                ComboBox {
                                                    id: langBlocksCombo
                                                    Layout.fillWidth: true
                                                    enabled: backend.currentSpecEditable
                                                    model: ["indent", "braces", "end", "none"]
                                                    Material.roundedScale: theme.radius
                                                }

                                                Label { text: qsTr("Comment Prefix") }
                                                TextField {
                                                    id: langCommentsField
                                                    Layout.fillWidth: true
                                                    enabled: backend.currentSpecEditable
                                                    Material.roundedScale: theme.radius
                                                }

                                                Label { text: qsTr("Target Language") }
                                                ComboBox {
                                                    id: langTargetCombo
                                                    Layout.fillWidth: true
                                                    enabled: backend.currentSpecEditable
                                                    model: ["rust", "js", "python", "c", "bash", "verilog"]
                                                    Material.roundedScale: theme.radius
                                                }
                                            }

                                            RowLayout {
                                                Layout.topMargin: 8
                                                spacing: 10
                                                Button {
                                                    id: applyOverviewBtn
                                                    text: qsTr("Apply Changes")
                                                    highlighted: true
                                                    enabled: backend.currentSpecEditable
                                                    Material.roundedScale: theme.radius
                                                    onClicked: backend.updateLanguageInfo(
                                                                   langNameField.text,
                                                                   langFromField.text,
                                                                   langToField.text,
                                                                   langBlocksCombo.currentText,
                                                                   langCommentsField.text,
                                                                   langTargetCombo.currentText,
                                                                   langDescField.text
                                                               )
                                                    contentItem: Label {
                                                        text: applyOverviewBtn.text
                                                        font: applyOverviewBtn.font
                                                        color: theme.accentForeground
                                                        horizontalAlignment: Text.AlignHCenter
                                                        verticalAlignment: Text.AlignVCenter
                                                    }
                                                }
                                            }
                                        }
                                    }
                                }

                                // SECTION 1: SYNTAX RULES
                                Item {
                                    ColumnLayout {
                                        anchors.fill: parent
                                        anchors.margins: 24
                                        spacing: 14

                                        RowLayout {
                                            Layout.fillWidth: true
                                            spacing: 12

                                            ColumnLayout {
                                                Layout.fillWidth: true
                                                spacing: 2
                                                Label {
                                                    text: qsTr("Syntax Rules")
                                                    font.pixelSize: 20
                                                    font.bold: true
                                                }
                                                Label {
                                                    text: qsTr("Write examples using $name captures (e.g. $cond, $body, $var:ident) and optional ?[...] blocks.")
                                                    color: win.mutedColor
                                                    font.pixelSize: 13
                                                    wrapMode: Text.WordWrap
                                                    Layout.fillWidth: true
                                                }
                                            }

                                            Button {
                                                id: addRuleBtn
                                                text: qsTr("+ Add Rule")
                                                highlighted: true
                                                enabled: backend.currentSpecEditable && backend.isSugarSpec
                                                Material.roundedScale: theme.radius
                                                onClicked: {
                                                    ruleNameField.text = "";
                                                    ruleSourceField.text = "";
                                                    ruleTargetField.text = "";
                                                    ruleHelperCheck.checked = false;
                                                    ruleHoistCheck.checked = false;
                                                    addRuleDialog.open();
                                                }
                                                contentItem: Label {
                                                    text: addRuleBtn.text
                                                    font: addRuleBtn.font
                                                    color: theme.accentForeground
                                                    horizontalAlignment: Text.AlignHCenter
                                                    verticalAlignment: Text.AlignVCenter
                                                }
                                            }
                                        }

                                        Rectangle {
                                            Layout.fillWidth: true
                                            visible: !backend.isSugarSpec
                                            color: win.surfaceColor
                                            border.color: win.borderColor
                                            border.width: 1
                                            radius: theme.radius
                                            implicitHeight: 90

                                            RowLayout {
                                                anchors.fill: parent
                                                anchors.margins: 16
                                                spacing: 12
                                                Label {
                                                    Layout.fillWidth: true
                                                    text: qsTr("This spec uses classic low-level grammar rules. Edit it in Raw TOML or create a new Readable spec to use the visual rule cards.")
                                                    wrapMode: Text.WordWrap
                                                }
                                                Button {
                                                    text: qsTr("Open Raw TOML")
                                                    Material.roundedScale: theme.radius
                                                    onClicked: backend.builderSection = 6
                                                }
                                            }
                                        }

                                        ListView {
                                            Layout.fillWidth: true
                                            Layout.fillHeight: true
                                            visible: backend.isSugarSpec
                                            clip: true
                                            spacing: 10
                                            model: backend.syntaxRules

                                            delegate: Rectangle {
                                                required property var modelData
                                                width: ListView.view.width
                                                implicitHeight: ruleCol.implicitHeight + 24
                                                color: win.surfaceColor
                                                border.color: win.borderColor
                                                border.width: 1
                                                radius: theme.radius

                                                ColumnLayout {
                                                    id: ruleCol
                                                    anchors.fill: parent
                                                    anchors.margins: 12
                                                    spacing: 8

                                                    RowLayout {
                                                        Layout.fillWidth: true
                                                        spacing: 8
                                                        Label {
                                                            text: modelData.name
                                                            font.bold: true
                                                            color: theme.accent
                                                        }
                                                        Label {
                                                            visible: modelData.helper
                                                            text: qsTr("helper")
                                                            color: win.mutedColor
                                                            font.pixelSize: 11
                                                        }
                                                        Label {
                                                            visible: modelData.hoist
                                                            text: qsTr("hoisted")
                                                            color: win.mutedColor
                                                            font.pixelSize: 11
                                                        }
                                                        Label {
                                                            visible: modelData.is_multi
                                                            text: qsTr("multi-variant")
                                                            color: win.mutedColor
                                                            font.pixelSize: 11
                                                        }
                                                        Item { Layout.fillWidth: true }
                                                        Button {
                                                            visible: backend.currentSpecEditable
                                                            text: qsTr("Up")
                                                            implicitHeight: 28
                                                            Material.roundedScale: theme.radius
                                                            onClicked: backend.moveSyntaxRule(modelData.name, "up")
                                                        }
                                                        Button {
                                                            visible: backend.currentSpecEditable
                                                            text: qsTr("Down")
                                                            implicitHeight: 28
                                                            Material.roundedScale: theme.radius
                                                            onClicked: backend.moveSyntaxRule(modelData.name, "down")
                                                        }
                                                        Button {
                                                            visible: backend.currentSpecEditable && !modelData.is_multi
                                                            text: qsTr("Edit")
                                                            implicitHeight: 28
                                                            Material.roundedScale: theme.radius
                                                            onClicked: {
                                                                ruleNameField.text = modelData.name;
                                                                ruleSourceField.text = modelData.source;
                                                                ruleTargetField.text = modelData.target;
                                                                ruleHelperCheck.checked = modelData.helper;
                                                                ruleHoistCheck.checked = modelData.hoist;
                                                                addRuleDialog.open();
                                                            }
                                                        }
                                                        Button {
                                                            visible: backend.currentSpecEditable
                                                            text: qsTr("Remove")
                                                            implicitHeight: 28
                                                            Material.roundedScale: theme.radius
                                                            onClicked: backend.removeSyntaxRule(modelData.name)
                                                        }
                                                    }

                                                    RowLayout {
                                                        Layout.fillWidth: true
                                                        spacing: 12

                                                        Rectangle {
                                                            Layout.fillWidth: true
                                                            implicitHeight: srcPatternLbl.implicitHeight + 16
                                                            color: theme.background
                                                            border.color: win.borderColor
                                                            border.width: 1
                                                            radius: 6
                                                            Label {
                                                                id: srcPatternLbl
                                                                anchors.fill: parent
                                                                anchors.margins: 8
                                                                text: modelData.source
                                                                font.family: "monospace"
                                                                font.pixelSize: 12
                                                                wrapMode: Text.WordWrap
                                                            }
                                                        }

                                                        Label {
                                                            text: "→"
                                                            font.pixelSize: 16
                                                            color: theme.accent
                                                        }

                                                        Rectangle {
                                                            Layout.fillWidth: true
                                                            implicitHeight: tgtPatternLbl.implicitHeight + 16
                                                            color: theme.background
                                                            border.color: win.borderColor
                                                            border.width: 1
                                                            radius: 6
                                                            Label {
                                                                id: tgtPatternLbl
                                                                anchors.fill: parent
                                                                anchors.margins: 8
                                                                text: modelData.target
                                                                font.family: "monospace"
                                                                font.pixelSize: 12
                                                                wrapMode: Text.WordWrap
                                                            }
                                                        }
                                                    }
                                                }
                                            }
                                        }
                                    }
                                }

                                // SECTION 2: EXPRESSIONS
                                Item {
                                    ColumnLayout {
                                        anchors.fill: parent
                                        anchors.margins: 24
                                        spacing: 14

                                        Label {
                                            text: qsTr("Expressions")
                                            font.pixelSize: 20
                                            font.bold: true
                                        }
                                        Label {
                                            text: qsTr("Define custom expression forms like casts ($lhs as $ty:type) or inline conditionals (when $c then $a else $b).")
                                            color: win.mutedColor
                                            font.pixelSize: 13
                                            wrapMode: Text.WordWrap
                                            Layout.fillWidth: true
                                        }

                                        RowLayout {
                                            Layout.fillWidth: true
                                            spacing: 8
                                            visible: backend.currentSpecEditable
                                            TextField {
                                                id: exprNameField
                                                Layout.preferredWidth: 120
                                                placeholderText: qsTr("Rule name")
                                                Material.roundedScale: theme.radius
                                            }
                                            TextField {
                                                id: exprSourceField
                                                Layout.fillWidth: true
                                                placeholderText: qsTr("Pattern (e.g. $lhs as $ty:type)")
                                                Material.roundedScale: theme.radius
                                            }
                                            TextField {
                                                id: exprTargetField
                                                Layout.fillWidth: true
                                                placeholderText: qsTr("Becomes (e.g. (($lhs) as $ty))")
                                                Material.roundedScale: theme.radius
                                            }
                                            Button {
                                                text: qsTr("Add")
                                                Material.roundedScale: theme.radius
                                                onClicked: {
                                                    backend.upsertExpressionRule(exprNameField.text, exprSourceField.text, exprTargetField.text);
                                                    exprNameField.clear();
                                                    exprSourceField.clear();
                                                    exprTargetField.clear();
                                                }
                                            }
                                        }

                                        ListView {
                                            Layout.fillWidth: true
                                            Layout.fillHeight: true
                                            clip: true
                                            spacing: 8
                                            model: backend.expressionRules

                                            delegate: Rectangle {
                                                required property var modelData
                                                width: ListView.view.width
                                                implicitHeight: 52
                                                color: win.surfaceColor
                                                border.color: win.borderColor
                                                border.width: 1
                                                radius: 8

                                                RowLayout {
                                                    anchors.fill: parent
                                                    anchors.leftMargin: 12
                                                    anchors.rightMargin: 12
                                                    spacing: 10
                                                    Label {
                                                        Layout.preferredWidth: 110
                                                        text: modelData.name
                                                        font.bold: true
                                                        color: theme.accent
                                                    }
                                                    Label {
                                                        Layout.fillWidth: true
                                                        text: modelData.source
                                                        font.family: "monospace"
                                                        elide: Text.ElideRight
                                                    }
                                                    Label { text: "→"; color: win.mutedColor }
                                                    Label {
                                                        Layout.fillWidth: true
                                                        text: modelData.target
                                                        font.family: "monospace"
                                                        elide: Text.ElideRight
                                                    }
                                                    Button {
                                                        visible: backend.currentSpecEditable
                                                        text: qsTr("Remove")
                                                        implicitHeight: 28
                                                        Material.roundedScale: theme.radius
                                                        onClicked: backend.removeExpressionRule(modelData.name)
                                                    }
                                                }
                                            }
                                        }
                                    }
                                }

                                // SECTION 3: OPERATORS
                                Item {
                                    ColumnLayout {
                                        anchors.fill: parent
                                        anchors.margins: 24
                                        spacing: 14

                                        Label {
                                            text: qsTr("Operators")
                                            font.pixelSize: 20
                                            font.bold: true
                                        }
                                        Label {
                                            text: qsTr("Map each operator symbol to target code using $a (left) and $b (right).")
                                            color: win.mutedColor
                                            font.pixelSize: 13
                                        }

                                        RowLayout {
                                            Layout.fillWidth: true
                                            spacing: 8
                                            visible: backend.currentSpecEditable
                                            TextField {
                                                id: opSymField
                                                Layout.preferredWidth: 120
                                                placeholderText: qsTr("Symbol (e.g. +)")
                                                Material.roundedScale: theme.radius
                                            }
                                            TextField {
                                                id: opTplField
                                                Layout.fillWidth: true
                                                placeholderText: qsTr("Becomes (e.g. ($a + $b))")
                                                Material.roundedScale: theme.radius
                                            }
                                            Button {
                                                text: qsTr("Add")
                                                Material.roundedScale: theme.radius
                                                onClicked: {
                                                    backend.upsertOperatorMapping(opSymField.text, opTplField.text);
                                                    opSymField.clear();
                                                    opTplField.clear();
                                                }
                                            }
                                        }

                                        ListView {
                                            Layout.fillWidth: true
                                            Layout.fillHeight: true
                                            clip: true
                                            spacing: 8
                                            model: backend.operatorMappings

                                            delegate: Rectangle {
                                                required property var modelData
                                                width: ListView.view.width
                                                implicitHeight: 44
                                                color: win.surfaceColor
                                                border.color: win.borderColor
                                                border.width: 1
                                                radius: 8

                                                RowLayout {
                                                    anchors.fill: parent
                                                    anchors.leftMargin: 12
                                                    anchors.rightMargin: 12
                                                    spacing: 12
                                                    Label {
                                                        Layout.preferredWidth: 90
                                                        text: modelData.symbol
                                                        font.family: "monospace"
                                                        font.bold: true
                                                        color: theme.accent
                                                    }
                                                    Label { text: "→"; color: win.mutedColor }
                                                    Label {
                                                        Layout.fillWidth: true
                                                        text: modelData.template
                                                        font.family: "monospace"
                                                        elide: Text.ElideRight
                                                    }
                                                    Button {
                                                        visible: backend.currentSpecEditable
                                                        text: qsTr("Remove")
                                                        implicitHeight: 28
                                                        Material.roundedScale: theme.radius
                                                        onClicked: backend.removeOperatorMapping(modelData.symbol)
                                                    }
                                                }
                                            }
                                        }
                                    }
                                }

                                // SECTION 3: TYPES
                                Item {
                                    ColumnLayout {
                                        anchors.fill: parent
                                        anchors.margins: 24
                                        spacing: 14

                                        Label {
                                            text: qsTr("Types")
                                            font.pixelSize: 20
                                            font.bold: true
                                        }
                                        Label {
                                            text: qsTr("Translate source type annotations into target language types (use $1, $2 for generics).")
                                            color: win.mutedColor
                                            font.pixelSize: 13
                                        }

                                        RowLayout {
                                            Layout.fillWidth: true
                                            spacing: 8
                                            visible: backend.currentSpecEditable
                                            TextField {
                                                id: typeSrcField
                                                Layout.preferredWidth: 160
                                                placeholderText: qsTr("Your type (e.g. int)")
                                                Material.roundedScale: theme.radius
                                            }
                                            TextField {
                                                id: typeTgtField
                                                Layout.fillWidth: true
                                                placeholderText: qsTr("Target type (e.g. i64)")
                                                Material.roundedScale: theme.radius
                                            }
                                            Button {
                                                text: qsTr("Add")
                                                Material.roundedScale: theme.radius
                                                onClicked: {
                                                    backend.upsertTypeMapping(typeSrcField.text, typeTgtField.text);
                                                    typeSrcField.clear();
                                                    typeTgtField.clear();
                                                }
                                            }
                                        }

                                        ListView {
                                            Layout.fillWidth: true
                                            Layout.fillHeight: true
                                            clip: true
                                            spacing: 8
                                            model: backend.typeMappings

                                            delegate: Rectangle {
                                                required property var modelData
                                                width: ListView.view.width
                                                implicitHeight: 44
                                                color: win.surfaceColor
                                                border.color: win.borderColor
                                                border.width: 1
                                                radius: 8

                                                RowLayout {
                                                    anchors.fill: parent
                                                    anchors.leftMargin: 12
                                                    anchors.rightMargin: 12
                                                    spacing: 12
                                                    Label {
                                                        Layout.preferredWidth: 120
                                                        text: modelData.source
                                                        font.family: "monospace"
                                                        font.bold: true
                                                        color: theme.accent
                                                    }
                                                    Label { text: "→"; color: win.mutedColor }
                                                    Label {
                                                        Layout.fillWidth: true
                                                        text: modelData.target
                                                        font.family: "monospace"
                                                        elide: Text.ElideRight
                                                    }
                                                    Button {
                                                        visible: backend.currentSpecEditable
                                                        text: qsTr("Remove")
                                                        implicitHeight: 28
                                                        Material.roundedScale: theme.radius
                                                        onClicked: backend.removeTypeMapping(modelData.source)
                                                    }
                                                }
                                            }
                                        }
                                    }
                                }

                                // SECTION 4: BUILTINS & METHODS
                                Item {
                                    RowLayout {
                                        anchors.fill: parent
                                        anchors.margins: 24
                                        spacing: 20

                                        // Built-in functions
                                        ColumnLayout {
                                            Layout.fillWidth: true
                                            Layout.fillHeight: true
                                            spacing: 10

                                            Label {
                                                text: qsTr("Built-in Functions")
                                                font.pixelSize: 17
                                                font.bold: true
                                            }

                                            RowLayout {
                                                Layout.fillWidth: true
                                                spacing: 6
                                                visible: backend.currentSpecEditable
                                                TextField {
                                                    id: builtinNameField
                                                    Layout.preferredWidth: 110
                                                    placeholderText: qsTr("Name")
                                                    Material.roundedScale: theme.radius
                                                }
                                                TextField {
                                                    id: builtinTplField
                                                    Layout.fillWidth: true
                                                    placeholderText: qsTr("Template ($1, $args)")
                                                    Material.roundedScale: theme.radius
                                                }
                                                Button {
                                                    text: qsTr("Add")
                                                    Material.roundedScale: theme.radius
                                                    onClicked: {
                                                        backend.upsertBuiltinMapping(builtinNameField.text, builtinTplField.text);
                                                        builtinNameField.clear();
                                                        builtinTplField.clear();
                                                    }
                                                }
                                            }

                                            ListView {
                                                Layout.fillWidth: true
                                                Layout.fillHeight: true
                                                clip: true
                                                spacing: 8
                                                model: backend.builtinMappings
                                                delegate: Rectangle {
                                                    required property var modelData
                                                    width: ListView.view.width
                                                    implicitHeight: 44
                                                    color: win.surfaceColor
                                                    border.color: win.borderColor
                                                    border.width: 1
                                                    radius: 8
                                                    RowLayout {
                                                        anchors.fill: parent
                                                        anchors.leftMargin: 12
                                                        anchors.rightMargin: 12
                                                        spacing: 8
                                                        Label {
                                                            Layout.preferredWidth: 85
                                                            text: modelData.name
                                                            font.family: "monospace"
                                                            font.bold: true
                                                            color: theme.accent
                                                        }
                                                        Label { text: "→"; color: win.mutedColor }
                                                        Label {
                                                            Layout.fillWidth: true
                                                            text: modelData.template
                                                            font.family: "monospace"
                                                            elide: Text.ElideRight
                                                        }
                                                        Button {
                                                            visible: backend.currentSpecEditable
                                                            text: qsTr("Remove")
                                                            implicitHeight: 28
                                                            Material.roundedScale: theme.radius
                                                            onClicked: backend.removeBuiltinMapping(modelData.name)
                                                        }
                                                    }
                                                }
                                            }
                                        }

                                        // Methods
                                        ColumnLayout {
                                            Layout.fillWidth: true
                                            Layout.fillHeight: true
                                            spacing: 10

                                            Label {
                                                text: qsTr("Methods")
                                                font.pixelSize: 17
                                                font.bold: true
                                            }

                                            RowLayout {
                                                Layout.fillWidth: true
                                                spacing: 6
                                                visible: backend.currentSpecEditable
                                                TextField {
                                                    id: methodNameField
                                                    Layout.preferredWidth: 110
                                                    placeholderText: qsTr("Name")
                                                    Material.roundedScale: theme.radius
                                                }
                                                TextField {
                                                    id: methodTplField
                                                    Layout.fillWidth: true
                                                    placeholderText: qsTr("Template ($self, $1)")
                                                    Material.roundedScale: theme.radius
                                                }
                                                Button {
                                                    text: qsTr("Add")
                                                    Material.roundedScale: theme.radius
                                                    onClicked: {
                                                        backend.upsertMethodMapping(methodNameField.text, methodTplField.text);
                                                        methodNameField.clear();
                                                        methodTplField.clear();
                                                    }
                                                }
                                            }

                                            ListView {
                                                Layout.fillWidth: true
                                                Layout.fillHeight: true
                                                clip: true
                                                spacing: 8
                                                model: backend.methodMappings
                                                delegate: Rectangle {
                                                    required property var modelData
                                                    width: ListView.view.width
                                                    implicitHeight: 44
                                                    color: win.surfaceColor
                                                    border.color: win.borderColor
                                                    border.width: 1
                                                    radius: 8
                                                    RowLayout {
                                                        anchors.fill: parent
                                                        anchors.leftMargin: 12
                                                        anchors.rightMargin: 12
                                                        spacing: 8
                                                        Label {
                                                            Layout.preferredWidth: 85
                                                            text: modelData.name
                                                            font.family: "monospace"
                                                            font.bold: true
                                                            color: theme.accent
                                                        }
                                                        Label { text: "→"; color: win.mutedColor }
                                                        Label {
                                                            Layout.fillWidth: true
                                                            text: modelData.template
                                                            font.family: "monospace"
                                                            elide: Text.ElideRight
                                                        }
                                                        Button {
                                                            visible: backend.currentSpecEditable
                                                            text: qsTr("Remove")
                                                            implicitHeight: 28
                                                            Material.roundedScale: theme.radius
                                                            onClicked: backend.removeMethodMapping(modelData.name)
                                                        }
                                                    }
                                                }
                                            }
                                        }
                                    }
                                }

                                // SECTION 5: RAW TOML
                                Item {
                                    ColumnLayout {
                                        anchors.fill: parent
                                        anchors.margins: 20
                                        spacing: 10

                                        RowLayout {
                                            Layout.fillWidth: true
                                            Label {
                                                text: qsTr("Raw TOML Spec")
                                                font.pixelSize: 16
                                                font.bold: true
                                            }
                                            Label {
                                                Layout.fillWidth: true
                                                text: backend.currentSpecPath
                                                color: win.mutedColor
                                                font.pixelSize: 12
                                                elide: Text.ElideMiddle
                                            }
                                        }

                                        Rectangle {
                                            Layout.fillWidth: true
                                            Layout.fillHeight: true
                                            color: win.surfaceColor
                                            border.color: specEditor.activeFocus ? theme.accent : win.borderColor
                                            border.width: 1
                                            radius: theme.radius
                                            clip: true

                                            ScrollView {
                                                anchors.fill: parent
                                                anchors.margins: 2
                                                clip: true

                                                TextArea {
                                                    id: specEditor
                                                    objectName: "specEditor"
                                                    padding: 12
                                                    text: backend.specContent
                                                    font.family: "monospace"
                                                    font.pixelSize: 13
                                                    wrapMode: TextEdit.NoWrap
                                                    selectByMouse: true
                                                    background: Item {}
                                                    Component.onCompleted: backend.attachHighlighter(specEditor.textDocument, "toml")
                                                    onTextChanged: {
                                                        if (text !== backend.specContent)
                                                            backend.specContent = text;
                                                    }
                                                }
                                            }
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
            }

            Rectangle {
                Layout.fillWidth: true
                implicitHeight: 1
                color: win.borderColor
            }

            // Minimal bottom status bar
            Rectangle {
                Layout.fillWidth: true
                implicitHeight: 30
                color: win.surfaceColor

                RowLayout {
                    anchors.fill: parent
                    anchors.leftMargin: 16
                    anchors.rightMargin: 16
                    spacing: 16

                    Label {
                        objectName: "statusLabel"
                        Layout.fillWidth: true
                        text: backend.statusMessage
                        color: win.mutedColor
                        elide: Text.ElideRight
                        font.pixelSize: 12
                    }

                    Label {
                        objectName: "lintBadge"
                        text: (backend.errorCount === 0 && backend.warningCount === 0)
                              ? qsTr("Valid spec")
                              : qsTr("%1 errors, %2 warnings").arg(backend.errorCount).arg(backend.warningCount)
                        color: backend.errorCount > 0 ? win.errorColor : (backend.warningCount > 0 ? win.warnColor : win.okColor)
                        font.pixelSize: 12
                        font.bold: true
                    }
                }
            }
        }
    }

    Dialog {
        id: addRuleDialog
        objectName: "addRuleDialog"
        title: qsTr("Add Syntax Rule")
        anchors.centerIn: Overlay.overlay
        modal: true
        padding: 20
        background: Rectangle {
            color: theme.background
            border.color: win.borderColor
            radius: theme.radius
        }

        ColumnLayout {
            implicitWidth: 480
            spacing: 10
            LayoutMirroring.enabled: win.rightToLeft
            LayoutMirroring.childrenInherit: true

            RowLayout {
                Layout.fillWidth: true
                spacing: 6
                Label {
                    text: qsTr("Presets:")
                    color: win.mutedColor
                    font.pixelSize: 12
                }
                Button {
                    text: qsTr("If")
                    implicitHeight: 28
                    Material.roundedScale: theme.radius
                    onClicked: {
                        ruleNameField.text = "if_stmt";
                        ruleSourceField.text = "if $cond:\n    $then";
                        ruleTargetField.text = "if $cond {\n    $then\n}";
                    }
                }
                Button {
                    text: qsTr("Function")
                    implicitHeight: 28
                    Material.roundedScale: theme.radius
                    onClicked: {
                        ruleNameField.text = "fn_def";
                        ruleSourceField.text = "def $name:ident():\n    $body";
                        ruleTargetField.text = "fn $name() {\n    $body\n}";
                        ruleHoistCheck.checked = true;
                    }
                }
                Button {
                    text: qsTr("While")
                    implicitHeight: 28
                    Material.roundedScale: theme.radius
                    onClicked: {
                        ruleNameField.text = "while_stmt";
                        ruleSourceField.text = "while $cond:\n    $body";
                        ruleTargetField.text = "while $cond {\n    $body\n}";
                    }
                }
                Button {
                    text: qsTr("Return")
                    implicitHeight: 28
                    Material.roundedScale: theme.radius
                    onClicked: {
                        ruleNameField.text = "return_stmt";
                        ruleSourceField.text = "return ?[$val]";
                        ruleTargetField.text = "return?[ $val];";
                    }
                }
            }

            TextField {
                id: ruleNameField
                Layout.fillWidth: true
                placeholderText: qsTr("Rule name (e.g. for_loop)")
                Material.roundedScale: theme.radius
            }

            Label { text: qsTr("When you write"); font.bold: true; font.pixelSize: 12 }
            Rectangle {
                Layout.fillWidth: true
                implicitHeight: 84
                color: win.surfaceColor
                border.color: win.borderColor
                border.width: 1
                radius: 6
                clip: true
                TextArea {
                    id: ruleSourceField
                    anchors.fill: parent
                    padding: 8
                    font.family: "monospace"
                    background: Item {}
                }
            }

            Label { text: qsTr("It becomes"); font.bold: true; font.pixelSize: 12 }
            Rectangle {
                Layout.fillWidth: true
                implicitHeight: 84
                color: win.surfaceColor
                border.color: win.borderColor
                border.width: 1
                radius: 6
                clip: true
                TextArea {
                    id: ruleTargetField
                    anchors.fill: parent
                    padding: 8
                    font.family: "monospace"
                    background: Item {}
                }
            }

            RowLayout {
                Layout.fillWidth: true
                spacing: 12
                CheckBox {
                    id: ruleHoistCheck
                    text: qsTr("Top-level declaration (hoist)")
                }
                CheckBox {
                    id: ruleHelperCheck
                    text: qsTr("Helper rule only")
                }
            }

            RowLayout {
                Layout.fillWidth: true
                spacing: 8
                Item { Layout.fillWidth: true }
                Button {
                    text: qsTr("Cancel")
                    Material.roundedScale: theme.radius
                    onClicked: addRuleDialog.close()
                }
                Button {
                    id: saveRuleBtn
                    text: qsTr("Add Rule")
                    highlighted: true
                    Material.roundedScale: theme.radius
                    onClicked: {
                        backend.upsertSyntaxRule(ruleNameField.text, ruleSourceField.text, ruleTargetField.text,
                                                 ruleHelperCheck.checked, ruleHoistCheck.checked);
                        addRuleDialog.close();
                    }
                    contentItem: Label {
                        text: saveRuleBtn.text
                        font: saveRuleBtn.font
                        color: theme.accentForeground
                        horizontalAlignment: Text.AlignHCenter
                        verticalAlignment: Text.AlignVCenter
                    }
                }
            }
        }
    }

    Dialog {
        id: newSpecDialog
        objectName: "newSpecDialog"
        title: qsTr("Create New Language")
        anchors.centerIn: Overlay.overlay
        modal: true
        padding: 20
        background: Rectangle {
            color: theme.background
            border.color: win.borderColor
            radius: theme.radius
        }

        ColumnLayout {
            implicitWidth: 380
            spacing: 10
            LayoutMirroring.enabled: win.rightToLeft
            LayoutMirroring.childrenInherit: true

            TextField {
                id: newSpecName
                Layout.fillWidth: true
                placeholderText: qsTr("Language name (e.g. mylang)")
                text: "mylang"
                Material.roundedScale: theme.radius
            }
            RowLayout {
                Layout.fillWidth: true
                spacing: 8
                TextField {
                    id: newSpecFrom
                    Layout.fillWidth: true
                    placeholderText: qsTr("Source ext (e.g. .ml)")
                    text: ".mylang"
                    Material.roundedScale: theme.radius
                }
                TextField {
                    id: newSpecTo
                    Layout.fillWidth: true
                    placeholderText: qsTr("Target ext (e.g. .rs)")
                    text: ".rs"
                    Material.roundedScale: theme.radius
                }
            }
            RowLayout {
                Layout.fillWidth: true
                spacing: 8
                ComboBox {
                    id: newSpecBlocks
                    Layout.fillWidth: true
                    model: ["indent", "braces", "end"]
                    Material.roundedScale: theme.radius
                }
                ComboBox {
                    id: newSpecTarget
                    Layout.fillWidth: true
                    model: ["rust", "js", "python", "c", "bash", "verilog"]
                    Material.roundedScale: theme.radius
                }
            }
            RowLayout {
                Layout.fillWidth: true
                spacing: 8
                Item { Layout.fillWidth: true }
                Button {
                    text: qsTr("Cancel")
                    Material.roundedScale: theme.radius
                    onClicked: newSpecDialog.close()
                }
                Button {
                    id: createSpecButton
                    text: qsTr("Create")
                    highlighted: true
                    Material.roundedScale: theme.radius
                    onClicked: {
                        backend.createNewSpec(newSpecName.text, newSpecFrom.text, newSpecTo.text,
                                              newSpecBlocks.currentText, newSpecTarget.currentText);
                        newSpecDialog.close();
                    }
                    contentItem: Label {
                        text: createSpecButton.text
                        font: createSpecButton.font
                        color: theme.accentForeground
                        horizontalAlignment: Text.AlignHCenter
                        verticalAlignment: Text.AlignVCenter
                    }
                }
            }
        }
    }

    Dialog {
        id: cloneDialog
        objectName: "cloneDialog"
        title: qsTr("Clone Language to User Folder")
        anchors.centerIn: Overlay.overlay
        modal: true
        padding: 20
        background: Rectangle {
            color: theme.background
            border.color: win.borderColor
            radius: theme.radius
        }

        ColumnLayout {
            implicitWidth: 340
            spacing: 12
            LayoutMirroring.enabled: win.rightToLeft
            LayoutMirroring.childrenInherit: true

            TextField {
                id: cloneNameField
                Layout.fillWidth: true
                placeholderText: qsTr("New language name")
                Material.roundedScale: theme.radius
            }
            RowLayout {
                Layout.fillWidth: true
                spacing: 8
                Item { Layout.fillWidth: true }
                Button {
                    text: qsTr("Cancel")
                    Material.roundedScale: theme.radius
                    onClicked: cloneDialog.close()
                }
                Button {
                    id: confirmCloneButton
                    text: qsTr("Clone")
                    highlighted: true
                    Material.roundedScale: theme.radius
                    onClicked: {
                        backend.cloneCurrentSpec(cloneNameField.text);
                        cloneDialog.close();
                    }
                    contentItem: Label {
                        text: confirmCloneButton.text
                        font: confirmCloneButton.font
                        color: theme.accentForeground
                        horizontalAlignment: Text.AlignHCenter
                        verticalAlignment: Text.AlignVCenter
                    }
                }
            }
        }
    }

    Popup {
        id: help
        objectName: "help"
        anchors.centerIn: Overlay.overlay
        modal: true
        focus: true
        padding: 24
        background: Rectangle {
            color: theme.background
            border.color: win.borderColor
            radius: theme.radius
        }

        ColumnLayout {
            spacing: 8
            LayoutMirroring.enabled: win.rightToLeft
            LayoutMirroring.childrenInherit: true

            Repeater {
                model: [
                    { keys: "Ctrl+1", action: qsTr("Switch to Playground") },
                    { keys: "Ctrl+2", action: qsTr("Switch to Language Builder") },
                    { keys: "Ctrl+S", action: qsTr("Save language spec") },
                    { keys: "Ctrl+R", action: qsTr("Run sample code") },
                    { keys: "Ctrl+T", action: qsTr("Run spec tests") },
                    { keys: "Ctrl+N", action: qsTr("Create new language") },
                    { keys: "F5", action: qsTr("Refresh languages") },
                    { keys: "? / Ctrl+/", action: qsTr("Show or hide the shortcuts") },
                    { keys: "Q", action: qsTr("Quit") }
                ]
                delegate: RowLayout {
                    required property var modelData
                    spacing: 24

                    Label {
                        Layout.preferredWidth: 110
                        text: modelData.keys
                        font.bold: true
                        color: theme.accent
                    }
                    Label {
                        text: modelData.action
                    }
                }
            }
        }
    }
}
