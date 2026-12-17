#include "highlighter.h"

#include "theme.h"

CodeHighlighter::CodeHighlighter(QTextDocument *parent, const QString &mode, Theme *theme)
    : QSyntaxHighlighter(parent), m_mode(mode), m_theme(theme) {
    rebuildRules();
    if (m_theme) {
        connect(m_theme, &Theme::changed, this, [this] {
            rebuildRules();
            rehighlight();
        });
    }
}

QColor CodeHighlighter::pickColor(const QString &key, const QColor &darkFallback,
                                  const QColor &lightFallback) const {
    if (m_theme) {
        const QVariantMap c = m_theme->colors();
        if (c.contains(key)) {
            const QColor col = c.value(key).value<QColor>();
            if (col.isValid())
                return col;
        }
        return m_theme->light() ? lightFallback : darkFallback;
    }
    return darkFallback;
}

void CodeHighlighter::rebuildRules() {
    m_rules.clear();

    const QColor kwColor = m_theme ? m_theme->accent() : QColor("#7aa2f7");
    const QColor strColor = pickColor("color2", QColor("#9ece6a"), QColor("#15803d"));
    const QColor numColor = pickColor("color3", QColor("#e0af68"), QColor("#b45309"));
    const QColor typeColor = pickColor("color6", QColor("#7dcfff"), QColor("#0284c7"));
    const QColor varColor = pickColor("color5", QColor("#bb9af7"), QColor("#7c3aed"));
    const QColor commentColor = pickColor("color8", QColor("#6b7280"), QColor("#64748b"));

    QTextCharFormat kwFmt;
    kwFmt.setForeground(kwColor);
    kwFmt.setFontWeight(QFont::Bold);

    QTextCharFormat typeFmt;
    typeFmt.setForeground(typeColor);

    QTextCharFormat varFmt;
    varFmt.setForeground(varColor);
    varFmt.setFontWeight(QFont::Bold);

    QTextCharFormat numFmt;
    numFmt.setForeground(numColor);

    QTextCharFormat strFmt;
    strFmt.setForeground(strColor);

    QTextCharFormat commentFmt;
    commentFmt.setForeground(commentColor);
    commentFmt.setFontItalic(true);

    if (m_mode == "toml") {
        Rule keyRule;
        keyRule.pattern = QRegularExpression(R"(^\s*[A-Za-z0-9_.-]+(?=\s*=))");
        keyRule.format = typeFmt;
        m_rules.append(keyRule);

        Rule secRule;
        secRule.pattern = QRegularExpression(R"(^\s*\[+[^\]]+\]+)");
        secRule.format = kwFmt;
        m_rules.append(secRule);

        Rule arrowRule;
        arrowRule.pattern = QRegularExpression(R"(=>)");
        arrowRule.format = kwFmt;
        m_rules.append(arrowRule);

        Rule strRule1;
        strRule1.pattern = QRegularExpression(R"("([^"\\]|\\.)*")");
        strRule1.format = strFmt;
        m_rules.append(strRule1);

        Rule strRule2;
        strRule2.pattern = QRegularExpression(R"('[^']*')");
        strRule2.format = strFmt;
        m_rules.append(strRule2);

        Rule capRule;
        capRule.pattern = QRegularExpression(R"(\$\{[^}]+\}|\$[A-Za-z_][A-Za-z0-9_]*(?::[A-Za-z0-9_*,+]+)?|\?\[)");
        capRule.format = varFmt;
        m_rules.append(capRule);

        Rule cmtRule;
        cmtRule.pattern = QRegularExpression(R"(#.*$)");
        cmtRule.format = commentFmt;
        m_rules.append(cmtRule);
    } else {
        Rule kwRule;
        kwRule.pattern = QRegularExpression(
            R"(\b(?:def|fn|let|mut|if|elif|else|for|in|while|return|break|continue|class|struct|impl|pub|use|true|false|True|False|None|when|then|as|and|or|not|match|var|function|circuit|fsm|table|wire|reg|memory|bundle|states|reset|reset_low|sync_reset|on|comb|connect|generate|test|simulate|clock|every|wait|tick|assert|print|done|always|output|module|endmodule|always_comb|always_ff|input|inout|begin|end|assign|casez|endcase|typedef|enum|localparam|genvar|AND|OR|XOR|NOT|NAND|NOR|XNOR|SHL|SHR|ASHR|HIGH|LOW|HIGH_Z|MUX|JOIN|REPEAT|ALL|ANY|PARITY)\b)");
        kwRule.format = kwFmt;
        m_rules.append(kwRule);

        Rule typeRule;
        typeRule.pattern = QRegularExpression(
            R"(\b(?:int|float|str|bool|list|dict|i64|i32|u64|usize|f64|String|Vec|HashMap|Self|bit|bits|signed|logic)\b)");
        typeRule.format = typeFmt;
        m_rules.append(typeRule);

        Rule numRule;
        numRule.pattern = QRegularExpression(R"(\b\d+(?:\.\d+)?(?:i64|f64|usize)?\b)");
        numRule.format = numFmt;
        m_rules.append(numRule);

        Rule strRule1;
        strRule1.pattern = QRegularExpression(R"("([^"\\]|\\.)*")");
        strRule1.format = strFmt;
        m_rules.append(strRule1);

        Rule strRule2;
        strRule2.pattern = QRegularExpression(R"('([^'\\]|\\.)*')");
        strRule2.format = strFmt;
        m_rules.append(strRule2);

        Rule cmtRule;
        cmtRule.pattern = QRegularExpression(R"((?:#|//).*$)");
        cmtRule.format = commentFmt;
        m_rules.append(cmtRule);
    }
}

void CodeHighlighter::highlightBlock(const QString &text) {
    for (const Rule &rule : std::as_const(m_rules)) {
        auto it = rule.pattern.globalMatch(text);
        while (it.hasNext()) {
            const auto m = it.next();
            setFormat(m.capturedStart(), m.capturedLength(), rule.format);
        }
    }
}
