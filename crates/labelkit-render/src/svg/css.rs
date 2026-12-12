//! CSS checks for `<style>` content and attribute values.
//!
//! cssparser decodes escapes, so `\75 rl(` is seen as `url(`.

use cssparser::{ParseError, ParseErrorKind, Parser, Token};
use labelkit::{Error, Result};

use super::policy::{MAX_DEPTH, external, invalid};

/// Reject at-rules, non-fragment `url()`/`src()`, malformed tokens, and deep nesting.
pub(super) fn check(css: &str, place: &str) -> Result<()> {
    let mut parser = Parser::new(css);
    walk(&mut parser, place, 1).map_err(|error| match error.kind {
        ParseErrorKind::Custom(error) => error,
        ParseErrorKind::Basic(_) => invalid(format!("Malformed CSS in {place}.")),
    })
}

fn walk(parser: &mut Parser<'_>, place: &str, depth: usize) -> Result<(), ParseError<Error>> {
    if depth > MAX_DEPTH {
        return Err(ParseError::custom(
            invalid(format!("CSS in {place} exceeds nesting depth {MAX_DEPTH}."))
                .with_hint("Simplify nested CSS functions and blocks."),
        ));
    }
    while let Ok(token) = parser.next_including_whitespace_and_comments().cloned() {
        let nested = match &token {
            Token::AtKeyword(_) => {
                return Err(ParseError::custom(
                    invalid(format!(
                        "CSS at-rules (such as @import) in {place} are not supported."
                    ))
                    .with_hint("Use plain selectors and declarations; pass fonts explicitly."),
                ));
            }
            Token::BadUrl(_) | Token::BadString(_) => {
                return Err(ParseError::custom(invalid(format!(
                    "Malformed CSS in {place}."
                ))));
            }
            Token::UnquotedUrl(url) if !url.starts_with('#') => {
                return Err(ParseError::custom(external(place)));
            }
            Token::Function(name)
                if name.eq_ignore_ascii_case("url") || name.eq_ignore_ascii_case("src") =>
            {
                Some(true)
            }
            Token::Function(_)
            | Token::ParenthesisBlock
            | Token::SquareBracketBlock
            | Token::CurlyBracketBlock => Some(false),
            _ => None,
        };
        if let Some(is_url) = nested {
            parser.parse_nested_block(|inner| {
                if is_url {
                    check_url_argument(inner, place)?;
                }
                walk(inner, place, depth + 1)
            })?;
        }
    }
    Ok(())
}

/// The first argument of `url(...)` or `src(...)` must be a `#fragment` string.
fn check_url_argument(parser: &mut Parser<'_>, place: &str) -> Result<(), ParseError<Error>> {
    let fragment = matches!(parser.next(), Ok(Token::QuotedString(url)) if url.starts_with('#'));
    if fragment {
        Ok(())
    } else {
        Err(ParseError::custom(external(place)))
    }
}

#[cfg(test)]
mod tests {
    use labelkit::ErrorCode;

    use super::*;

    fn code(css: &str) -> Option<ErrorCode> {
        check(css, "test").err().map(|error| error.code)
    }

    #[test]
    fn allows_fragments_and_plain_values() {
        assert_eq!(code("fill: url(#g); stroke: url('#h')"), None);
        assert_eq!(code("M60 30 h40 v8"), None);
        assert_eq!(code("'Roboto Mono', monospace"), None);
    }

    #[test]
    fn rejects_external_urls_at_rules_and_depth() {
        assert_eq!(
            code("url(http://x/a.png)"),
            Some(ErrorCode::ExternalResource)
        );
        assert_eq!(
            code("url('data:image/png;base64,AA')"),
            Some(ErrorCode::ExternalResource)
        );
        assert_eq!(code("src(\"a.woff\")"), Some(ErrorCode::ExternalResource));
        assert_eq!(code(r"\75 rl(x.png)"), Some(ErrorCode::ExternalResource));
        assert_eq!(code(r"\75 rl('x.png')"), Some(ErrorCode::ExternalResource));
        assert_eq!(code("@import 'x.css';"), Some(ErrorCode::InvalidSvg));
        assert_eq!(
            code("a { b { @font-face {} } }"),
            Some(ErrorCode::InvalidSvg)
        );
        assert_eq!(code("url(a b)"), Some(ErrorCode::InvalidSvg));
        assert_eq!(code("'unterminated\nstring'"), Some(ErrorCode::InvalidSvg));
        assert_eq!(code(&"(".repeat(65)), Some(ErrorCode::InvalidSvg));
        assert_eq!(code(&"(".repeat(63)), None);
    }
}
