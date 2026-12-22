//! Commands and global options (`docs/plano/12-cli.md` §3), in the user's language.

use clap::{Arg, ArgAction, Command};
use yai_protocol::Language;

/// Global options that only `exec` follows so far, or nothing yet.
pub const NOT_YET: [&str; 10] = [
    "profile",
    "permission-mode",
    "allowed-tools",
    "disallowed-tools",
    "add-dir",
    "connect",
    "bare",
    "verbose",
    "continue",
    "resume",
];

/// Commands that exist in the plan and do nothing yet.
const SOON: [(&str, &str, &str); 1] = [("pair", "Parear o celular", "Pair a phone")];

pub fn command(language: Language) -> Command {
    let t = move |pt: &'static str, en: &'static str| match language {
        Language::PtBr => pt,
        Language::En => en,
    };
    let flag = |name: &'static str, help| {
        Arg::new(name)
            .long(name)
            .global(true)
            .action(ArgAction::SetTrue)
            .help(help)
    };
    let option = |name: &'static str, value: &'static str, help| {
        Arg::new(name)
            .long(name)
            .global(true)
            .value_name(value)
            .help(help)
    };
    let required = |name: &'static str, help| Arg::new(name).required(true).help(help);
    let sub = |name: &'static str, about| Command::new(name).about(about);

    let mut root = Command::new("yai")
        .about(t(
            "Yai: agente de código local, no seu computador.",
            "Yai: a local coding agent, on your computer.",
        ))
        .version(env!("CARGO_PKG_VERSION"))
        .arg(Arg::new("prompt").help(t("Primeiro pedido", "First request")))
        .arg(option("model", "ID", t("Modelo a usar", "Model to use")))
        .arg(option(
            "profile",
            "ID",
            t("Perfil de hardware", "Hardware profile"),
        ))
        .arg(
            option(
                "permission-mode",
                t("MODO", "MODE"),
                t(
                    "plan, manual, acceptEdits, auto, dontAsk ou fullAccess",
                    "plan, manual, acceptEdits, auto, dontAsk or fullAccess",
                ),
            )
            .value_parser(|text: &str| {
                yai_core::config::parse_mode(text).ok_or("unknown permission mode")
            }),
        )
        .arg(
            option(
                "allowed-tools",
                t("REGRA", "RULE"),
                t("Liberar (repita)", "Allow (repeat)"),
            )
            .action(ArgAction::Append),
        )
        .arg(
            option(
                "disallowed-tools",
                t("REGRA", "RULE"),
                t("Proibir (repita)", "Forbid (repeat)"),
            )
            .action(ArgAction::Append),
        )
        .arg(option(
            "add-dir",
            t("PASTA", "DIR"),
            t("Outra pasta de trabalho", "Another work folder"),
        ))
        .arg(option(
            "connect",
            "URL",
            t("Usar um yai-server já rodando", "Use a running yai-server"),
        ))
        .arg(
            option("lang", t("IDIOMA", "LANG"), t("pt-BR ou en", "pt-BR or en")).value_parser(
                |text: &str| yai_core::config::parse_language(text).ok_or("expected pt-BR or en"),
            ),
        )
        .arg(flag(
            "bare",
            t(
                "Sem extensões nem memória do projeto",
                "No extensions or project memory",
            ),
        ))
        .arg(flag("verbose", t("Mais detalhes", "More detail")))
        .arg(flag(
            "plain",
            t(
                "Texto linear em vez da interface (leitores de tela, logs)",
                "Linear text instead of the interface (screen readers, logs)",
            ),
        ))
        .arg(
            flag(
                "continue",
                t("Continuar a última sessão", "Continue the last session"),
            )
            .short('c'),
        )
        .arg(
            option(
                "resume",
                "ID",
                t("Continuar uma sessão", "Continue a session"),
            )
            .num_args(0..=1),
        )
        .subcommand(
            sub(
                "exec",
                t(
                    "Rodar sem interface, para scripts",
                    "Run without an interface, for scripts",
                ),
            )
            .arg(
                Arg::new("print")
                    .short('p')
                    .long("prompt")
                    .value_name(t("PEDIDO", "REQUEST"))
                    .allow_hyphen_values(true)
                    .help(t(
                        "O pedido; a entrada padrão é anexada",
                        "The request; standard input is appended",
                    )),
            )
            .arg(
                Arg::new("output-format")
                    .long("output-format")
                    .value_name(t("FORMATO", "FORMAT"))
                    .value_parser(["text", "json", "stream-json"])
                    .default_value("text")
                    .help(t("Saída", "Output")),
            )
            .arg(
                Arg::new("input-format")
                    .long("input-format")
                    .value_name(t("FORMATO", "FORMAT"))
                    .value_parser(["text", "stream-json"])
                    .default_value("text")
                    .help(t("Entrada", "Input")),
            )
            .arg(
                Arg::new("json-schema")
                    .long("json-schema")
                    .value_name(t("ARQUIVO", "FILE"))
                    .help(t(
                        "Formato exigido da resposta",
                        "Shape the answer must have",
                    )),
            )
            .arg(
                Arg::new("on-question")
                    .long("on-question")
                    .value_name(t("AÇÃO", "ACTION"))
                    .value_parser(["fail", "first", "skip"])
                    .default_value("fail")
                    .help(t(
                        "Se o agente perguntar algo",
                        "When the agent asks something",
                    )),
            ),
        )
        .subcommand(
            sub("eval", t("Avaliações", "Evaluations"))
                .subcommand_required(true)
                .subcommand(
                    sub("run", t("Rodar as tarefas", "Run the tasks"))
                        .arg(option(
                            "tasks",
                            t("PASTA", "DIR"),
                            t(
                                "Tarefas (padrão: evals/tasks)",
                                "Tasks (default: evals/tasks)",
                            ),
                        ))
                        .arg(option(
                            "task",
                            "ID",
                            t(
                                "Só as que têm isto no nome",
                                "Only those with this in the name",
                            ),
                        ))
                        .arg(option(
                            "out",
                            t("ARQUIVO", "FILE"),
                            t("Gravar o relatório", "Write the report"),
                        )),
                ),
        )
        .subcommand(sub(
            "hw",
            t("Hardware e perfil escolhido", "Hardware and chosen profile"),
        ))
        .subcommand(
            sub(
                "chat",
                t(
                    "Uma pergunta ao modelo (provisório)",
                    "One question to the model (provisional)",
                ),
            )
            .arg(required("text", t("A pergunta", "The question"))),
        )
        .subcommand(
            sub(
                "server",
                t("llama-server (provisório)", "llama-server (provisional)"),
            )
            .subcommand_required(true)
            .subcommand(sub("install", t("Baixar", "Download")))
            .subcommand(
                sub("start", t("Rodar um modelo", "Run a model"))
                    .arg(required("id", t("Modelo", "Model"))),
            ),
        )
        .subcommand(
            sub("models", t("Gerenciar modelos", "Manage models"))
                .subcommand_required(true)
                .subcommand(
                    sub("list", t("Listar", "List")).arg(
                        Arg::new("real")
                            .long("real")
                            .action(ArgAction::SetTrue)
                            .help(t("Mostra os nomes reais", "Shows the real names")),
                    ),
                )
                .subcommand(sub(
                    "tiers",
                    t("Modelo de cada camada", "The model of each tier"),
                ))
                .subcommand(
                    sub("pull", t("Baixar", "Download")).arg(required("id", t("Modelo", "Model"))),
                )
                .subcommand(
                    sub("import", t("Usar um arquivo GGUF", "Use a GGUF file"))
                        .arg(required("file", t("Arquivo", "File"))),
                )
                .subcommand(
                    sub("rm", t("Apagar", "Delete")).arg(required("id", t("Modelo", "Model"))),
                )
                .subcommand(
                    sub("bench", t("Medir velocidade", "Measure speed"))
                        .arg(Arg::new("id").help(t("Modelo", "Model"))),
                ),
        )
        .subcommand(
            sub(
                "config",
                t("Ver e mudar a configuração", "Read and change settings"),
            )
            .subcommand_required(true)
            .subcommand(sub("get", t("Ver", "Read")).arg(Arg::new("key").help(t("Chave", "Key"))))
            .subcommand(
                sub("set", t("Mudar", "Change"))
                    .arg(required("key", t("Chave", "Key")))
                    .arg(required("value", t("Valor", "Value")))
                    .arg(
                        Arg::new("project")
                            .long("project")
                            .action(ArgAction::SetTrue)
                            .help(t("No arquivo do projeto", "In the project's file")),
                    ),
            ),
        )
        .subcommand(sub("doctor", t("Diagnóstico", "Diagnosis")))
        .subcommand(
            sub("agents", t("Agentes personalizados", "Custom agents"))
                .subcommand(sub("list", t("Listar", "List")))
                .subcommand(
                    sub("new", t("Criar um agente", "Create an agent"))
                        .arg(required("name", t("Nome", "Name"))),
                ),
        )
        .subcommand(
            sub("mcp", t("Servidores MCP", "MCP servers"))
                .subcommand(sub("list", t("Listar", "List")))
                .subcommand(sub(
                    "serve",
                    t("Oferecer a Yai por MCP", "Offer Yai over MCP"),
                ))
                .subcommand(
                    sub(
                        "new",
                        t(
                            "Criar um servidor neste projeto",
                            "Create a server in this project",
                        ),
                    )
                    .arg(required("name", t("Nome", "Name")))
                    .arg(option(
                        "language",
                        "rust|typescript|python",
                        t("Linguagem", "Language"),
                    )),
                )
                .subcommand(
                    sub(
                        "test",
                        t(
                            "Listar e chamar as ferramentas de um servidor",
                            "List and call a server's tools",
                        ),
                    )
                    .arg(required("name", t("Nome", "Name")))
                    .arg(
                        Arg::new("list")
                            .long("list")
                            .action(ArgAction::SetTrue)
                            .help(t("Só listar", "List only")),
                    ),
                )
                .subcommand(
                    sub("add", t("Adicionar um servidor", "Add a server"))
                        .arg(required("name", t("Nome", "Name")))
                        .arg(option("url", "URL", t("Endereço HTTP", "HTTP address")))
                        .arg(
                            option(
                                "env",
                                "VAR=VALUE",
                                t("Variável nome=valor", "Variable name=value"),
                            )
                            .action(ArgAction::Append),
                        )
                        .arg(
                            option(
                                "header",
                                "NAME=VALUE",
                                t("Cabeçalho nome=valor", "Header name=value"),
                            )
                            .action(ArgAction::Append),
                        )
                        .arg(
                            Arg::new("project")
                                .long("project")
                                .action(ArgAction::SetTrue)
                                .help(t("Gravar no projeto", "Write to the project")),
                        )
                        .arg(
                            Arg::new("command")
                                .num_args(1..)
                                .last(true)
                                .help(t("Programa e argumentos", "Program and arguments")),
                        ),
                )
                .subcommand(
                    sub("remove", t("Remover um servidor", "Remove a server"))
                        .arg(required("name", t("Nome", "Name")))
                        .arg(
                            Arg::new("project")
                                .long("project")
                                .action(ArgAction::SetTrue)
                                .help(t("Do projeto", "The project's")),
                        ),
                ),
        )
        .subcommand(
            sub("skills", t("Skills instaladas", "Installed skills"))
                .subcommand(sub("list", t("Listar", "List")))
                .subcommand(
                    sub("add", t("Instalar", "Install"))
                        .arg(required(
                            "source",
                            t("Pasta, .zip ou endereço git", "Folder, .zip or git address"),
                        ))
                        .arg(
                            Arg::new("yes")
                                .long("yes")
                                .action(ArgAction::SetTrue)
                                .help(t("Instalar sem perguntar", "Install without asking")),
                        ),
                )
                .subcommand(
                    sub("remove", t("Remover", "Remove")).arg(required("name", t("Nome", "Name"))),
                )
                .subcommand(
                    sub("new", t("Criar uma skill", "Create a skill"))
                        .arg(required("name", t("Nome", "Name"))),
                ),
        )
        .subcommand(
            sub("audit", t("O que o agente fez", "What the agent did"))
                .arg(
                    Arg::new("session")
                        .long("session")
                        .value_name("ID")
                        .help(t("Só de uma sessão", "Of one session only")),
                )
                .arg(
                    Arg::new("tool")
                        .long("tool")
                        .value_name(t("NOME", "NAME"))
                        .help(t("Só de uma ferramenta", "Of one tool only")),
                )
                .arg(
                    Arg::new("result")
                        .long("result")
                        .value_name(t("RESULTADO", "RESULT"))
                        .value_parser(["ok", "error", "denied"])
                        .help(t("Só com este resultado", "With this result only")),
                )
                .arg(
                    Arg::new("here")
                        .long("here")
                        .action(ArgAction::SetTrue)
                        .help(t("Só desta pasta", "Of this folder only")),
                )
                .arg(
                    Arg::new("limit")
                        .long("limit")
                        .value_name("N")
                        .value_parser(clap::value_parser!(usize))
                        .default_value("50")
                        .help(t("Quantas (0: todas)", "How many (0: all)")),
                )
                .subcommand(
                    sub("undo", t("Desfazer uma mudança", "Undo a change")).arg(
                        Arg::new("id")
                            .required(true)
                            .value_parser(clap::value_parser!(i64))
                            .help(t("Número da ação", "Number of the action")),
                    ),
                ),
        )
        .subcommand(
            sub("about", t("Sobre a Yai", "About Yai")).arg(
                Arg::new("licenses")
                    .long("licenses")
                    .action(ArgAction::SetTrue)
                    .help(t("Licenças e créditos", "Licenses and credits")),
            ),
        )
        .subcommand(
            sub("update", t("Atualizar a Yai", "Update Yai")).arg(
                Arg::new("check")
                    .long("check")
                    .action(ArgAction::SetTrue)
                    .help(t(
                        "Só ver se há versão nova",
                        "Only look for a newer version",
                    )),
            ),
        )
        .subcommand(sub(
            "serve",
            t(
                "API local para o app e para `--connect`",
                "Local API for the app and for `--connect`",
            ),
        ))
        .subcommand(sub(
            "acp",
            t("Servidor para editores (ACP)", "Server for editors (ACP)"),
        ));
    for (name, pt, en) in SOON {
        // Takes anything, so that the answer is "coming soon" and not a usage error.
        let rest = Arg::new("rest")
            .num_args(0..)
            .trailing_var_arg(true)
            .allow_hyphen_values(true)
            .hide(true);
        let soon = t("(em breve)", "(coming soon)");
        root = root.subcommand(
            Command::new(name)
                .about(format!("{} {soon}", t(pt, en)))
                .arg(rest),
        );
    }
    root = root
        .disable_help_flag(true)
        .disable_version_flag(true)
        .disable_help_subcommand(true)
        .arg(
            Arg::new("help")
                .short('h')
                .long("help")
                .global(true)
                .action(ArgAction::Help)
                .help(t("Mostrar a ajuda", "Show help")),
        )
        .arg(
            Arg::new("version")
                .short('V')
                .long("version")
                .action(ArgAction::Version)
                .help(t("Mostrar a versão", "Show the version")),
        );
    headings(root, "yai", language)
}

/// Clap writes its headings in English only: give each command its own.
fn headings(command: Command, path: &str, language: Language) -> Command {
    let [usage, commands, arguments, options, placeholder, one] = match language {
        Language::PtBr => [
            "Uso",
            "Comandos",
            "Argumentos",
            "Opções",
            "[OPÇÕES]",
            "COMANDO",
        ],
        Language::En => [
            "Usage",
            "Commands",
            "Arguments",
            "Options",
            "[OPTIONS]",
            "COMMAND",
        ],
    };
    let mut line = format!("{path} {placeholder}");
    let mut template = "{about}\n\n".to_owned();
    let has_commands = command.get_subcommands().next().is_some();
    let positionals: Vec<_> = command
        .get_positionals()
        .filter(|a| !a.is_hide_set())
        .map(|a| {
            let name = a.get_id().as_str().to_uppercase();
            if a.is_required_set() {
                format!("<{name}>")
            } else {
                format!("[{name}]")
            }
        })
        .collect();
    for name in &positionals {
        line = format!("{line} {name}");
    }
    if has_commands {
        line = format!("{line} [{one}]");
        template.push_str(&format!(
            "{usage}: {{usage}}\n\n{commands}:\n{{subcommands}}\n\n"
        ));
    } else {
        template.push_str(&format!("{usage}: {{usage}}\n\n"));
    }
    if !positionals.is_empty() {
        template.push_str(&format!("{arguments}:\n{{positionals}}\n\n"));
    }
    template.push_str(&format!("{options}:\n{{options}}"));

    let names: Vec<String> = command
        .get_subcommands()
        .map(|c| c.get_name().to_owned())
        .collect();
    let mut command = command.help_template(template).override_usage(line);
    for name in names {
        let path = format!("{path} {name}");
        command = command.mut_subcommand(name, |c| headings(c, &path, language));
    }
    command
}
