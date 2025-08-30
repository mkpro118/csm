use atty::Stream;
use indicatif::{ProgressBar, ProgressStyle};
use openai_api_rs::v1::api::OpenAIClient;
use openai_api_rs::v1::chat_completion::{self, ChatCompletionRequest};
use openai_api_rs::v1::common::GPT4_O;
use owo_colors::OwoColorize;
use std::env;
use std::process::Command;
use std::time::{Duration, Instant};

const MODEL: &str = GPT4_O;
const PROMPT: &str = "You are an expert at understanding git diffs and \
suggesting a commit message. You do not use conventional commits, rather you \
use human friendly language. You always use ASCII characters.

You always write commit messages shorter than 80 characters. \
Your commit messages aim to describe the logical change that the diff shows. \
Your output must be simple ascii, do not format as MarkDown, do not use the \
markdown code block (Do not use the backticks).

Your commit message format is the following:
\"
[Title]

[A narrative description or explanation as to why the change was made]
\"

This style of commit messages is used so that the change is understandable by \
future readers.


This is an excellent example of a commit message, write your commit messages \
like this one.

\"
Remove +1 day offset from appointment occurrence calculation

Previously, the logic added an extra day to `endsOn` for daily/weekly \
recurrences under the assumption that the end date should be treated as \
exclusive (like a for-loop boundary). However, the data model was updated to \
use an **inclusive end date**, meaning `endsOn` itself is the true boundary.

This change removes the unnecessary `+1 day` offset to prevent generating \
occurrences that spill past the intended range.
\"
";

const MIN_STEP_DURATION: Duration = Duration::from_millis(500);

const GIT_CMSG_SCRIPT: &str = include_str!("../scripts/git-csm.sh");

const USAGE_AND_HELP: &str = include_str!("../README.md");

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let show_help = std::env::args()
        .skip(1)
        .any(|arg| arg == "--help" || arg == "-h");
    if show_help {
        println!("{}", USAGE_AND_HELP);
        std::process::exit(0);
    }
    let print_script =
        std::env::args().skip(1).any(|arg| arg == "--print-script");
    if print_script {
        // println! adds an extra newline (file already has trailing newline)
        print!("{}", GIT_CMSG_SCRIPT);
        std::process::exit(0);
    }
    let exit_code = real_main().await;
    std::process::exit(exit_code);
}

async fn get_diff(
    spinner: Option<&ProgressBar>,
    diff_args: &[String],
) -> Result<String, &'static str> {
    let step_start = Instant::now();
    if let Some(s) = spinner {
        s.set_prefix(format!("{}", "[1/4]".bold().dimmed()));
        s.set_message("Analyzing git diff...");
    }

    let diff_output =
        get_git_diff(diff_args).ok_or("Failed to get git diff.")?;

    let elapsed = step_start.elapsed();
    if elapsed < MIN_STEP_DURATION {
        tokio::time::sleep(MIN_STEP_DURATION - elapsed).await;
    }

    Ok(diff_output)
}

async fn create_prompt(
    spinner: Option<&ProgressBar>,
    api_key: String,
    user_message: Option<String>,
    diff_output: &str,
) -> Result<(OpenAIClient, ChatCompletionRequest), &'static str> {
    let step_start = Instant::now();
    if let Some(s) = spinner {
        s.set_prefix(format!("{}", "[2/4]".bold().dimmed()));
        s.set_message("Creating prompt for OpenAI...");
    }

    let client = OpenAIClient::builder()
        .with_api_key(api_key)
        .build()
        .map_err(|_| "Failed to create OpenAI client.")?;

    let request_message = match user_message {
        Some(description) => format!(
            "{PROMPT}\n\nDescription of the changes: {description}\n\nChanges diff:\n{diff_output}"
        ),
        None => format!("{PROMPT}\n\nChanges diff:\n{diff_output}"),
    };

    let req = ChatCompletionRequest::new(
        MODEL.to_string(),
        vec![chat_completion::ChatCompletionMessage {
            role: chat_completion::MessageRole::user,
            content: chat_completion::Content::Text(request_message),
            name: None,
            tool_calls: None,
            tool_call_id: None,
        }],
    );

    let elapsed = step_start.elapsed();
    if elapsed < MIN_STEP_DURATION {
        tokio::time::sleep(MIN_STEP_DURATION - elapsed).await;
    }

    Ok((client, req))
}

async fn openai_request(
    spinner: Option<&ProgressBar>,
    mut client: OpenAIClient,
    req: ChatCompletionRequest,
) -> Result<String, &'static str> {
    let generation_msg =
        "Generating commit message with ".to_owned() + MODEL + "...";
    let step_start = Instant::now();
    if let Some(s) = spinner {
        s.set_prefix(format!("{}", "[3/4]".bold().dimmed()));
        s.set_message(generation_msg);
    } else {
        eprintln!("{}", generation_msg.as_str());
    }

    let result = client
        .chat_completion(req)
        .await
        .map_err(|_| "Failed to get completion from OpenAI.")?;

    let elapsed = step_start.elapsed();
    if elapsed < MIN_STEP_DURATION {
        tokio::time::sleep(MIN_STEP_DURATION - elapsed).await;
    }

    result
        .choices
        .first()
        .and_then(|choice| choice.message.content.clone())
        .ok_or(
            "Failed to get commit message suggestions from the API response.",
        )
}

async fn format_output(spinner: Option<&ProgressBar>, content: &str) -> String {
    let step_start = Instant::now();
    if let Some(s) = spinner {
        s.set_prefix(format!("{}", "[4/4]".bold().dimmed()));
        s.set_message("Formatting output...");
    }

    let formatted_message = format_to_80_chars(content);

    let elapsed = step_start.elapsed();
    if elapsed < MIN_STEP_DURATION {
        tokio::time::sleep(MIN_STEP_DURATION - elapsed).await;
    }

    formatted_message
}

async fn real_main() -> i32 {
    let is_tty = atty::is(Stream::Stdout);

    let print_error = |msg: &str| {
        let error_prefix = "Error:";
        if is_tty {
            eprintln!("{} {}", error_prefix.red().bold(), msg.red());
        } else {
            eprintln!("{error_prefix} {msg}");
        }
    };

    let Ok(api_key) = env::var("OPENAI_API_KEY") else {
        print_error("OPENAI_API_KEY is not set.");
        return 1;
    };

    let args = std::env::args().skip(1);

    // --- Argument Parsing ---
    let (user_message, diff_args) = parse_args(args);

    // --- Setup Spinner for TTY ---
    let spinner = if is_tty {
        let s = ProgressBar::new_spinner();
        s.set_style(
            ProgressStyle::default_spinner()
                .tick_strings(&[
                    "⠋", "⠙", "⠹", "⠸", "⠼", "⠴", "⠦", "⠧", "⠇", "⠏",
                ])
                .template("{spinner:.cyan} {prefix} {msg}")
                .expect("Failed to parse progress bar template"),
        );
        s.enable_steady_tick(Duration::from_millis(80));
        Some(s)
    } else {
        None
    };

    // --- Step 1 ---
    let diff_output = match get_diff(spinner.as_ref(), &diff_args).await {
        Ok(output) => output,
        Err(msg) => {
            if let Some(s) = &spinner {
                s.finish_and_clear();
            }
            print_error(msg);
            return 1;
        }
    };

    if diff_output.is_empty() {
        if let Some(s) = spinner {
            s.finish_and_clear();
        }
        let command = diff_args.join(" ");
        let msg = format!("No changes found for 'git diff {command}'");
        if is_tty {
            println!("{}", msg.yellow());
        }
        return 0;
    }

    // --- Step 2 ---
    let (client, req) = match create_prompt(
        spinner.as_ref(),
        api_key,
        user_message,
        &diff_output,
    )
    .await
    {
        Ok(result) => result,
        Err(msg) => {
            if let Some(s) = &spinner {
                s.finish_and_clear();
            }
            print_error(msg);
            return 1;
        }
    };

    // --- Step 3 ---
    let content = match openai_request(spinner.as_ref(), client, req).await {
        Ok(result) => result,
        Err(msg) => {
            if let Some(s) = &spinner {
                s.finish_and_clear();
            }
            print_error(msg);
            return 1;
        }
    };

    // --- Step 4 ---
    let formatted_message = format_output(spinner.as_ref(), &content).await;

    if let Some(s) = spinner {
        s.finish_and_clear();
    }

    println!("{}", formatted_message.as_str());

    0
}

// -- utils --

fn parse_args(
    args: impl Iterator<Item = String>,
) -> (Option<String>, Vec<String>) {
    let mut user_message: Option<String> = None;
    let mut prev_was_user_message_flag = false;
    let diff_args = args
        .filter(|arg| {
            if arg == "-m" {
                prev_was_user_message_flag = true;
                false
            } else if prev_was_user_message_flag {
                user_message = Some(arg.to_owned());
                prev_was_user_message_flag = false;
                false
            } else {
                true
            }
        })
        .collect::<Vec<_>>();
    (user_message, diff_args)
}

fn get_git_diff(git_args: &[String]) -> Option<String> {
    let mut git_command = Command::new("git");
    let unpaged_git_command = git_command.arg("--no-pager");
    let mut git_diff_command: &mut Command = unpaged_git_command
        .arg("diff")
        .arg("-w")
        .arg("--minimal")
        .arg("--no-color");

    for arg in git_args {
        git_diff_command = git_diff_command.arg(arg);
    }

    let output = match git_diff_command.output() {
        Ok(out) => out,
        Err(err) => {
            eprintln!("Error Occurred running git-diff\n{err}");
            return None;
        }
    };

    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        eprintln!("git-diff command failed:\n{stderr}");
        return None;
    }

    let buf = String::from_utf8_lossy(&output.stdout);
    Some(buf.to_string())
}

fn format_to_80_chars(message: &str) -> String {
    let mut result = String::new();

    // Sanitize the input: trim whitespace and remove potential wrapping quotes or backticks.
    let mut sanitized = message.trim();

    // Handle markdown code blocks e.g. ```\n...``` or ```rust\n...```
    if sanitized.starts_with("```") && sanitized.ends_with("```") {
        sanitized = sanitized
            .strip_prefix("```")
            .unwrap_or(sanitized)
            .strip_suffix("```")
            .unwrap_or(sanitized)
            .trim();
        // remove optional language hint
        if let Some(pos) = sanitized.find('\n') {
            sanitized = sanitized[pos..].trim();
        }
    }

    // Handle single wrapping characters
    if (sanitized.starts_with('`') && sanitized.ends_with('`'))
        || (sanitized.starts_with('"') && sanitized.ends_with('"'))
        || (sanitized.starts_with('\'') && sanitized.ends_with('\''))
    {
        sanitized = &sanitized[1..sanitized.len() - 1];
    }

    for input_line in sanitized.lines() {
        if input_line.trim().is_empty() {
            if !result.is_empty() {
                result.push('\n');
            }
            result.push('\n');
            continue;
        }

        let mut line = String::new();
        for word in input_line.split_whitespace() {
            if line.len() + word.len() < 80 {
                if !line.is_empty() {
                    line.push(' ');
                }
                line.push_str(word);
            } else {
                if !result.is_empty() && !result.ends_with("\n\n") {
                    result.push('\n');
                }
                result.push_str(&line);
                line.clear();
                line.push_str(word);
            }
        }
        if !line.is_empty() {
            if !result.is_empty() && !result.ends_with("\n\n") {
                result.push('\n');
            }
            result.push_str(&line);
        }
    }

    result.trim_start().to_string()
}
