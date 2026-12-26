package com.sona.android.app.ui.component

import androidx.compose.ui.graphics.Color
import androidx.compose.ui.text.LinkAnnotation
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontStyle
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextDecoration
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test

class SonaMarkdownParserTest {
    @Test
    fun `parseMarkdownBlocks parses headings, lists, tab indentation, blockquotes, rules, code, and paragraphs`() {
        val md = """
            # Main Title
            ### Subheading

            First paragraph line
            second paragraph line.

            - Bullet one
            ${'\t'}* Nested tab bullet
            1. Ordered one
            2) Ordered two

            > Quoted line one
            > Quoted line two

            ---

            ````kotlin
            ```not a closing fence
            val x = 1
            ````
        """.trimIndent()

        val blocks = parseMarkdownBlocks(md)

        assertEquals(
            listOf(
                MarkdownBlock.Heading(level = 1, text = "Main Title"),
                MarkdownBlock.Heading(level = 3, text = "Subheading"),
                MarkdownBlock.Paragraph("First paragraph line\nsecond paragraph line."),
                MarkdownBlock.BulletItem(text = "Bullet one", indentLevel = 0),
                MarkdownBlock.BulletItem(text = "Nested tab bullet", indentLevel = 1),
                MarkdownBlock.OrderedItem(marker = "1.", text = "Ordered one", indentLevel = 0),
                MarkdownBlock.OrderedItem(marker = "2)", text = "Ordered two", indentLevel = 0),
                MarkdownBlock.Blockquote("Quoted line one\nQuoted line two"),
                MarkdownBlock.HorizontalRule,
                MarkdownBlock.CodeBlock(code = "```not a closing fence\nval x = 1", language = "kotlin"),
            ),
            blocks,
        )
    }

    @Test
    fun `parseMarkdownBlocks keeps unclosed fenced code block intact during streaming`() {
        val blocks = parseMarkdownBlocks("Summary:\n\n```python\nprint('hi')")

        assertEquals(
            listOf(
                MarkdownBlock.Paragraph("Summary:"),
                MarkdownBlock.CodeBlock(code = "print('hi')", language = "python"),
            ),
            blocks,
        )
    }

    @Test
    fun `parseInlineMarkdown styles bold, italic, code, strike, links and preserves snake_case and intraword double underscores`() {
        val styled = parseInlineMarkdown(
            text = "Use `foo_bar` with **bold**, *italic*, ~~old~~, and [Sona](https://sona.app) plus snake_case_id and foo__bar__baz",
            codeBg = Color.LightGray,
            linkColor = Color.Blue,
        )

        assertEquals(
            "Use foo_bar with bold, italic, old, and Sona plus snake_case_id and foo__bar__baz",
            styled.text,
        )
        assertTrue(styled.spanStyles.any { it.item.fontFamily == FontFamily.Monospace })
        assertTrue(styled.spanStyles.any { it.item.fontWeight == FontWeight.Bold })
        assertTrue(styled.spanStyles.any { it.item.fontStyle == FontStyle.Italic })
        assertTrue(styled.spanStyles.any { it.item.textDecoration == TextDecoration.LineThrough })
        val links = styled.getLinkAnnotations(0, styled.length)
        assertEquals(1, links.size)
        val linkUrl = (links.single().item as LinkAnnotation.Url).url
        assertEquals("https://sona.app", linkUrl)
    }

    @Test
    fun `parseInlineMarkdown handles triple bold-italic, nested bold-italic, and streaming partial delimiters`() {
        val triple = parseInlineMarkdown(
            text = "***bold italic*** and ___also___ and **bold *inner***",
            codeBg = Color.LightGray,
            linkColor = Color.Blue,
        )
        assertEquals("bold italic and also and bold inner", triple.text)
        assertTrue(triple.spanStyles.any { it.item.fontWeight == FontWeight.Bold && it.item.fontStyle == FontStyle.Italic })
        assertTrue(triple.spanStyles.any { it.item.fontWeight == FontWeight.Bold && it.start == 25 })
        assertTrue(triple.spanStyles.any { it.item.fontStyle == FontStyle.Italic && it.start == 30 && it.end == 35 })

        val partial = parseInlineMarkdown(
            text = "Streaming **unfinished* and `open",
            codeBg = Color.LightGray,
            linkColor = Color.Blue,
        )
        assertEquals("Streaming **unfinished* and `open", partial.text)
        assertTrue(partial.spanStyles.isEmpty())
    }

    @Test
    fun `parseInlineMarkdown skips inline code and escapes when scanning closing delimiters`() {
        val styled = parseInlineMarkdown(
            text = "**Use `a**b` here** and *2 \\* 3* and [click `a]b`](https://en.wikipedia.org/wiki/Kotlin_(programming_language))",
            codeBg = Color.LightGray,
            linkColor = Color.Blue,
        )

        assertEquals(
            "Use a**b here and 2 * 3 and click a]b",
            styled.text,
        )
        assertTrue(styled.spanStyles.any { it.item.fontWeight == FontWeight.Bold && it.start == 0 && it.end == 13 })
        assertTrue(styled.spanStyles.any { it.item.fontStyle == FontStyle.Italic && it.start == 18 && it.end == 23 })
        val links = styled.getLinkAnnotations(0, styled.length)
        assertEquals(1, links.size)
        assertEquals(
            "https://en.wikipedia.org/wiki/Kotlin_(programming_language)",
            (links.single().item as LinkAnnotation.Url).url,
        )
    }

    @Test
    fun `parseInlineMarkdown ignores unsafe or bare link schemes and caps recursion depth`() {
        val unsafe = parseInlineMarkdown(
            text = "[click](javascript:alert(1)) [bare](https://) [empty](mailto:)",
            codeBg = Color.LightGray,
            linkColor = Color.Blue,
        )

        assertEquals("[click](javascript:alert(1)) [bare](https://) [empty](mailto:)", unsafe.text)
        assertTrue(unsafe.getLinkAnnotations(0, unsafe.length).isEmpty())

        val deeplyNested = "${"*".repeat(30)}deep${"*".repeat(30)}"
        val parsedDeep = parseInlineMarkdown(
            text = deeplyNested,
            codeBg = Color.LightGray,
            linkColor = Color.Blue,
        )
        assertTrue(parsedDeep.text.contains("deep"))
    }

    @Test
    fun `parseMarkdownBlocks parses GFM tables with compact separators and stops at following blocks`() {
        val md = """
            | Owner | Task | Priority |
            | -- | :-: | -: |
            | Alice | Ship **v1** | High |
            | Bob | a \| b | Low |
            ## Next | Section
        """.trimIndent()

        val blocks = parseMarkdownBlocks(md)

        assertEquals(
            listOf(
                MarkdownBlock.Table(
                    headers = listOf("Owner", "Task", "Priority"),
                    alignments = listOf(null, MarkdownTableAlign.CENTER, MarkdownTableAlign.RIGHT),
                    rows = listOf(
                        listOf("Alice", "Ship **v1**", "High"),
                        listOf("Bob", "a | b", "Low"),
                    ),
                ),
                MarkdownBlock.Heading(level = 2, text = "Next | Section"),
            ),
            blocks,
        )
    }
}
