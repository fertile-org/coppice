---
title: FAQ
metaTitle: "FAQ Coppice : agents, plans, revue et tarif"
description: "Faites tourner Claude Code, Codex, Cursor et 6 autres CLI sur un tableau. Approuvez le plan, relisez le diff, et gardez les abonnements CLI déjà payés."
---

# FAQ

<a id="can-i-run-several-agent-clis-on-one-board"></a>

## Puis-je faire tourner plusieurs CLI d’agents sur un même tableau ?
Oui. Coppice fait tourner Claude Code, Codex, Cursor et 6 autres CLI sur un tableau : OpenCode, Kilo Code, GitHub Copilot, Qwen Code, Kimi Code et Grok. Plusieurs tickets peuvent tourner en même temps. La liste complète est sur [Fournisseurs](/docs/providers).

<a id="do-parallel-tickets-share-one-checkout"></a>

## Les tickets en parallèle partagent-ils le même checkout ?
Non. Chaque ticket a son propre worktree git, donc les agents travaillent sur des branches séparées et ne touchent pas à votre checkout principal. Vous pouvez suivre un lancement sur le ticket pendant qu’il tourne.

<a id="can-planning-coding-and-review-use-different-models"></a>

## Le plan, le code et la revue peuvent-ils utiliser des modèles différents ?
Oui. Chaque agent a un rôle, comme PM, Technical Lead ou Backend Engineer, et tourne sur une CLI. Vous choisissez le modèle de cet agent, donc l’agent qui écrit le plan et celui qui écrit le code peuvent utiliser des CLI ou des modèles différents.

<a id="do-i-approve-a-plan-before-code-is-written"></a>

## Dois-je approuver un plan avant que le code soit écrit ?
Oui. Appuyez sur **Run agent**, et votre agent PM écrit un plan. Le ticket attend en Plan Review jusqu’à ce que vous approuviez ce plan ou demandiez des changements. La planification ne modifie pas le code du ticket.

<a id="can-i-skip-planning-for-a-small-task"></a>

## Puis-je sauter la planification pour une petite tâche ?
Oui. Activez **Skip planning** sur le ticket, et il passe directement de Backlog à Ready. Utilisez-le quand le changement est assez petit pour ne pas avoir besoin d’un plan écrit d’abord.

<a id="how-do-i-review-an-agents-change"></a>

## Comment relire le changement d’un agent ?
Les agents construisent, relisent et testent le changement sur la branche du ticket. Quand le travail est prêt, vous ouvrez le diff git dans Coppice. Vous pouvez commenter n’importe quelle ligne et renvoyer ce retour à l’agent.

<a id="does-accept-merge-the-change"></a>

## Accepter fusionne-t-il le changement ?
Non. **Accept** et **Merge…** sont deux étapes distinctes. Après avoir accepté, vous choisissez quand fusionner. Si des fichiers entrent en conflit avec main, Coppice ne touche pas à main et liste les fichiers en conflit.

<a id="is-coppice-free"></a>

## Coppice est-il gratuit ?
Oui. Coppice est gratuit et open source sous licence Apache-2.0. Vous n’avez besoin ni d’un compte Coppice, ni d’un nouvel abonnement Coppice. Il utilise les CLI de code que vous faites déjà tourner, avec les abonnements ou les clés d’API que ces CLI ont déjà.

<a id="which-platforms-does-coppice-run-on"></a>

## Sur quelles plateformes Coppice tourne-t-il ?
Coppice est une application de bureau qui tourne en local sur votre machine. Les paquets officiels sont un `.dmg` pour macOS et un `.deb` pour Linux. Sur Windows 11, vous pouvez faire tourner la version Linux via WSL. Voir [Installer](/docs/install).
