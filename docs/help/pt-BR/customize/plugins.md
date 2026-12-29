# Plugins

Um plugin acrescenta comandos próprios em [[menu.tools > menu.tools.plugins]]:
uma caixa de embalagem, um layout de corte, uma forma que você desenha
sempre, ou um recurso que faz falta. É um script, escrito em JavaScript
como os do painel [[docker.scripts]], que você instala uma vez e depois
roda pelo menu. Plugins podem ser compartilhados como arquivos `.js`.

## Para instalar um plugin {#install}

1. Escolha [[menu.tools > menu.tools.plugins > menu.tools.plugin_install]].
2. Escolha o arquivo `.js` do plugin. Com o plugin ativo, procure seus
   comandos e ferramentas de tela em [[menu.tools > menu.tools.plugins]].
   Se houver vários comandos comuns, eles ficam em um submenu.

Para acessar os comandos de camada, clique com o botão direito em uma
camada no painel [[docker.objects]] e abra [[menu.tools.plugins]].

Instalar um plugin com o mesmo nome substitui o script e mantém o
estado de ativação. Se os comandos sumirem depois de uma atualização,
confira **[[dialog.plugins_on]]** no [Gerenciador de plugins](#manager).

Os comandos de um plugin podem ter atalhos de teclado: procure-os pelo nome
em [[menu.tools > menu.tools.options > menu.tools.options_customization]] e dê teclas
a eles como a qualquer outro comando.

## Para escrever um plugin {#write}

1. Escolha [[menu.tools > menu.tools.plugins > menu.tools.plugin_new]]. O
   painel [[docker.scripts]] abre com um plugin de exemplo de dois comandos.
2. Altere o nome e a descrição do plugin. Dê um `name` a cada comando
   do exemplo e escreva a função `run()` para trabalhar com o desenho
   (veja [Scripts e automação](scripts.md)).
3. Clique em [[docker.install_plugin]].

Um plugin define um objeto, `TraceDrawPlugin`:

```js
const TraceDrawPlugin = {
  name: 'Caixas',
  description: 'Caixas de embalagem.',
  version: '1.0',
  commands: [
    { name: 'Caixa quadrada', run() { ActiveLayer.CreateRectangle(20, 20, 50, 50); } },
  ],
};
```

As mudanças de cada comando são um passo de desfazer. O que ele imprime
vai para a saída do painel [[docker.scripts]]. Quando um comando para com
erro, a barra de status diz o motivo, e o que ele fez antes do erro fica.

## O Gerenciador de plugins {#manager}

[[menu.tools > menu.tools.plugins > menu.tools.plugin_manager]] lista os
plugins instalados. Abra **[[plugin.manager_details]]** para ver a descrição,
os comandos e as ações de gerenciamento do plugin. Os indicadores mostram
o que o script pode fazer ao ser executado. Instale apenas scripts de
confiança. Plugins de script não têm manifesto de permissões e não
declaram o acesso à rede. Clicar em um indicador não concede nem revoga
permissões.

- **[[dialog.plugins_on]]** Desligado, o plugin continua instalado, mas
  seus comandos saem do menu.
- **[[dialog.plugins_edit]]** Abre o plugin no painel [[docker.scripts]],
  para alterá-lo e instalá-lo de novo.
- **[[plugin.manager_reload]]** Lê o script de novo quando o arquivo
  original está disponível. O estado de ativação é mantido.
- **[[dialog.plugins_remove]]** Primeiro desmarque **[[dialog.plugins_on]]**.
  Depois abra **[[plugin.manager_details]]** e escolha **[[dialog.plugins_remove]]**.

Os plugins ficam guardados com as suas preferências.
