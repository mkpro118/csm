#!/usr/bin/env sh
#
# This defines a helper function for the 'csm' git alias.
# It intelligently parses arguments to distinguish between options for csm,
# options for git commit, and file paths.

# SYNTAX:
#    catch STDOUT_VARIABLE STDERR_VARIABLE COMMAND [ARG1[ ARG2[ ...[ ARGN]]]]
#
# DESCRIPTION:
#    Executes a command, captures its stdout, stderr, and exit code,
#    and assigns them to the specified variables.
#
# EXAMPLE:
#    catch stdout stderr ls -l /nonexistent-file
#    echo "STDOUT: '${stdout}'"
#    echo "STDERR: '${stderr}'"
#    echo "EXIT CODE: ${?}"
catch() {
    # Validate that we have at least three arguments.
    if [ "$#" -lt 3 ]; then
        printf "Usage: catch STDOUT_VARIABLE STDERR_VARIABLE COMMAND [ARGS...]\n" >&2
        return 2 # Return a specific error code for incorrect usage.
    fi

    local stdout_var="$1"
    local stderr_var="$2"
    shift 2 # The remaining arguments are the command to execute.

    local tmp_stderr
    # Create a secure temporary file to hold stderr. Exit if mktemp fails.
    tmp_stderr=$(mktemp) || return 1

    # Local variables to hold the command's output and status.
    local stdout_val
    local exit_code

    # Execute the command:
    # 1. Its stdout is captured by the command substitution `$(...)` into `stdout_val`.
    # 2. Its stderr is redirected to the temporary file.
    stdout_val=$("${@}" 2> "$tmp_stderr")
    exit_code=$?

    # Read the contents of the temporary stderr file into a variable.
    local stderr_val
    stderr_val=$(<"$tmp_stderr")

    # Clean up by removing the temporary file.
    rm "$tmp_stderr"

    # Assign the captured stdout and stderr to the variables named by the caller.
    # `printf -v` is a safe and modern way to perform indirect variable assignment.
    printf -v "$stdout_var" '%s' "$stdout_val"
    printf -v "$stderr_var" '%s' "$stderr_val"

    # Return the original command's exit code.
    return "$exit_code"
}

git_csm() {
    number_of_staged_files=$(git diff --name-only --staged | wc -l)

    if [ $number_of_staged_files -eq 0 ]; then
        echo "No staged files. Aborting commit." >&2;
        echo "Use raw git commit with \`--patch\` or empty commit." >&2;
        return 1;
    fi

    # Helper function to print a detailed, copy-pasteable help message
    # if the script encounters an argument it cannot parse.
    print_help() {
        echo "Error: Complex argument combination detected or invalid argument provided." >&2;
        echo "" >&2;
        echo "Please run the equivalent commands manually:" >&2;
        echo "" >&2;
        echo "# Step 1: Generate and copy the commit message" >&2;
        csm_help_cmd="csm ${csm_options[*]}";
        if [ ${#pathspecs[@]} -gt 0 ]; then csm_help_cmd="$csm_help_cmd -- ${pathspecs[*]}"; fi;
        echo "$csm_help_cmd" >&2;
        echo "" >&2;
        echo "# Step 2: Manually run the commit command" >&2;
        commit_help_cmd="git commit ${git_commit_options[*]}";
        commit_help_cmd="$commit_help_cmd -m \"<paste message from step 1 here>\"";
        if [ ${#pathspecs[@]} -gt 0 ]; then commit_help_cmd="$commit_help_cmd -- ${pathspecs[*]}"; fi;
        echo "$commit_help_cmd" >&2;
    }

    # Initialize arrays to hold arguments for each command.
    # csm always starts with --staged to operate on the index.
    csm_options=("--staged");
    git_commit_options=();
    pathspecs=();
    # A flag to handle arguments that take a value, like -m "message".
    skip_next=false;

    # --- Argument Parsing Loop ---
    # Iterate through all arguments passed to the `git csm` command.
    while [ "$#" -gt 0 ]; do
        arg="$1";
        # If the previous argument was -m, we need to skip its value.
        if [ "$skip_next" = true ]; then
            skip_next=false;
            shift;
            continue;
        fi;

        # Use a case statement to sort arguments into categories.
        case "$arg" in
            # If the argument is -m, it belongs to csm along with its value ($2).
            -m)
                csm_options+=("$arg" "$2");
                # Set flag to skip the next argument on the next loop iteration.
                skip_next=true;
                ;;
            # Any other argument starting with a dash is assumed to be for git commit.
            -*)
                # We will supply the revision vs pathspec separator ourselves
                if [ "$arg" != "--" ]; then
                    git_commit_options+=("$arg");
                fi
                ;;
            # If it is not a flag, check if it is a valid file known to git.
            *)
                if git ls-files --error-unmatch -- "$arg" >/dev/null 2>&1; then
                    # If it is a valid path, add it to the pathspecs array.
                    pathspecs+=("$arg");
                else
                    # If it is not a known file, trigger the help message and exit.
                    print_help;
                    return 1;
                fi;
                ;;
        esac;
        # Move to the next argument.
        shift;
    done;

    # --- Command Assembly ---
    # Create final argument lists for both commands.
    final_csm_args=("${csm_options[@]}");
    final_commit_args=("${git_commit_options[@]}");

    # If any file paths were provided, append them to both command argument lists,
    # preceded by "--" to prevent ambiguity between file names and branch names.
    if [ ${#pathspecs[@]} -gt 0 ]; then
        final_csm_args+=("--" "${pathspecs[@]}");
        final_commit_args+=("--" "${pathspecs[@]}");
    fi;

    # --- Command Execution ---
    # Run csm, capture its output, and crucially check its exit code.
    catch COMMIT_MSG CSM_ERROR csm "${final_csm_args[@]}";
    CSM_EXIT_CODE=$?;

    case "$CSM_ERROR" in
        Generating*)
            echo "stderr: ${CSM_ERROR}" >&2
            ;;
    esac

    if [ $CSM_EXIT_CODE -ne 0 ]; then
        echo "csm command failed with exit code $CSM_EXIT_CODE. Aborting commit." >&2;
        echo "stdout: $COMMIT_MSG";
        echo "stderr: $CSM_ERROR";
        # print_help
        return 1;
    fi;

    # Also check if the message is empty (e.g., no diff found).
    if [ -z "$COMMIT_MSG" ]; then
        echo "csm did not generate a message. Aborting commit." >&2;
        return 1;
    fi;

    # If all checks pass, execute the final git commit command with the generated message.
    git commit --edit -m "$COMMIT_MSG" "${final_commit_args[@]}";
}

git_csm "$@"
