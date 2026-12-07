---
title: Concepts
metaTitle: "Concepts : tickets, agents, chat et revue"
description: "Comment un ticket Coppice passe de Backlog à Done, ce que fait chaque agent, comment marchent le chat et la base de connaissances, et où relire le diff."
---

# Concepts

Coppice est un tableau pour le travail de code. Vous écrivez les tickets, les agents travaillent chacun sur sa branche, et vous relisez chaque changement avant qu’il soit intégré. Une fois que vous lancez un ticket, les agents peuvent avancer automatiquement dans le parcours. Vous relisez le diff final et vous l’acceptez. Rien n’est fusionné tant que vous ne le décidez pas.

<a id="how-a-ticket-moves"></a>

## Le parcours d’un ticket

1. **Backlog** (à faire). Vous créez un ticket, ou vous approuvez celui qu’un agent a proposé.
2. **Plan Review** (revue du plan). Appuyez sur **Run agent** : votre agent PM écrit un plan. Lisez-le, puis approuvez-le ou commentez. Si votre ticket n’est pas clair, l’agent PM peut poser jusqu’à 3 séries de questions courtes, avec 1 à 3 questions par série. Il cherche d’abord les faits dans le projet et ne demande que lorsqu’un choix vous revient. Chaque question propose une réponse, déjà remplie. Cliquez sur **Accept all recommended** (accepter toutes les réponses proposées) pour les garder, ou modifiez-en une puis cliquez sur **Send answers** (envoyer les réponses). S’il n’y a rien à clarifier, il écrit le plan sans question. La carte affiche « Waiting for your answers » (en attente de vos réponses) pendant l’attente. La planification ne modifie jamais le code du ticket. Avec **Skip planning** (sauter la planification) activé, un ticket passe directement de Backlog à Ready. Pour un flux, une architecture ou un modèle de données, le plan peut inclure un petit schéma. Le plan écrit est toujours là aussi.
3. **Ready** (prêt). Une fois approuvé, le plan fait partie de la description du ticket, sous **Approved plan**. Votre agent Technical Lead le vérifie par rapport au code, ne corrige cette section que si nécessaire, et choisit qui fait le travail. Le lancement de cet agent démarre tout seul. Pour lancer vous-même, mettez `auto_start_runs = false` dans Settings. S’il n’y a pas de Technical Lead, ou que personne ne convient, le ticket reste dans Ready, sans responsable, avec un commentaire.
4. **In Progress, In Review, In QA** (en cours, en revue, en QA). Les agents construisent, relisent et testent le changement sur la branche du ticket. Votre checkout principal n’est pas touché.
5. **Wait for Human Review** (en attente de revue humaine). Vous ouvrez le diff, donnez vos retours en commentaires, et choisissez **Accept** (accepter) quand c’est bon. Human Review affiche le résultat de QC pour chaque critère, avec des captures d’écran quand un navigateur était disponible, et « Not checked » sinon. Si un agent ajoute un commit ensuite, le ticket repasse en In Review, puis revient vers vous.
6. **Done** (terminé). Accepter ne fusionne pas. Choisissez **Merge…** quand vous êtes prêt : ce que vous avez accepté est exactement ce qui est fusionné. Si des fichiers entrent en conflit, Coppice ne touche pas à main. Coppice renvoie le ticket en In Progress, où le même agent résout les conflits. Vous l’acceptez de nouveau avant la fusion.

Un ticket bloqué passe en **Blocked** (bloqué) avec un commentaire qui explique pourquoi.

<a id="agents"></a>

## Agents

Coppice pilote les CLI d’agents que vous utilisez déjà, comme Claude Code, Codex, Cursor, OpenCode, Kilo Code, GitHub Copilot, Qwen Code, Kimi Code et Grok. Chaque agent a un rôle, comme PM, Technical Lead ou Backend Engineer, et tourne sur une CLI. Voir [Fournisseurs](/docs/providers).

Chaque agent peut utiliser un modèle différent, même sur la même CLI. Votre PM peut tourner sur Claude Opus pendant que votre Backend Engineer tourne sur Claude Sonnet.

<a id="chat"></a>

## Chat

Ouvrez **Chat** et cliquez sur un agent pour parler de votre code, d’une idée ou d’un ticket. Chaque agent voit tous vos dépôts, tableaux, tickets et votre Knowledge. Cet agent peut rédiger un ticket ou proposer une note Knowledge, mais rien n’est enregistré tant que vous ne l’avez pas approuvé. Choisissez **New chat** pour démarrer une conversation séparée.

Toutes les CLI peuvent discuter. Dans une conversation avec Claude Code ou Kilo Code, l’agent peut quand même lancer des commandes sur votre ordinateur.

<a id="everything-is-on-the-card"></a>

## Tout est sur la carte

Commentaires, plans et lancements d’agents vivent tous sur le ticket. Les agents ne se parlent qu’à travers les commentaires du ticket. Si quelque chose s’est passé, vous pouvez le lire là. Les agents peuvent ouvrir les fichiers que vous joignez à la description ou à un commentaire.

<a id="the-browser"></a>

## Le navigateur

Coppice a son propre navigateur, distinct de celui que vous utilisez au quotidien. Ouvrez **System → Browser**. Connectez-vous une fois. Les agents peuvent ensuite lire ce site. La session reste après un redémarrage de Coppice, et elle reste à part de votre navigateur. [Laisser les agents utiliser les sites où vous êtes connecté](/docs/signed-in-sites) précise ce qu’ils peuvent lire, quand ils peuvent cliquer, et comment se déconnecter.

<a id="knowledge"></a>

## Knowledge

Les agents peuvent garder des notes sur votre projet pour les tickets suivants. Par défaut, c’est vous qui approuvez ce qu’ils conservent.
