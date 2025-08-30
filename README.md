csm - AI-powered git commit message generator

USAGE:
    csm [OPTIONS] [diff_args]

DESCRIPTION:
    Generates a commit message based on the provided git diff. It uses the
    OpenAI API to create a human-friendly commit message that describes the
    logical change.

OPTIONS:
    -m [message]    Provide a brief description or additional context about
                    the changes. This will be included in the prompt to the AI.

    --print-script  Prints a shell script that can be used to set up 'git csm'
                    as a git subcommand.

    -h, --help      Prints this help message.

diff_args:
    Any arguments that can be passed to the 'git diff' command. For example,
    '--staged', 'HEAD~1', or a specific file path. If no arguments are
    provided, it will use the equivalent of 'git diff -w --minimal'.

    We always pass the `-w --minimal` flags to minimize total context window.

ENVIRONMENT VARIABLES:
    OPENAI_API_KEY    Your OpenAI API key. This is required to make requests
                      to the OpenAI API.

EXAMPLES:
    # Generate a commit message for staged changes
    csm --staged

    # Generate a commit message for changes since the last commit
    csm HEAD~1

    # Provide additional context for the changes
    csm --staged -m "Refactor the authentication logic"
