---
title: Laisser les agents utiliser les sites où vous êtes connecté
metaTitle: "Sites où vos agents sont connectés"
description: "Connectez-vous une fois dans le navigateur de Coppice. Les agents ouvrent ces sites, les lisent et font des captures. Le clic reste bloqué sans votre accord."
---

# Laisser les agents utiliser les sites où vous êtes connecté

Une partie du travail que vous confiez à un agent est derrière une connexion : un site de staging, un issue privé, un document que seule votre équipe peut ouvrir. L’application de bureau a son propre navigateur pour cela. Vous vous y connectez une fois. Les agents peuvent ensuite ouvrir le site et le lire. Le navigateur que vous utilisez tous les jours n’entre pas en jeu.

## Ce qu’un agent peut faire

Dans l’application de bureau, un agent peut :

- Ouvrir une adresse web, puis l’adresse suivante quand il doit suivre un lien
- Lire la page, y compris une page où vous êtes connecté
- Faire une capture de cette page
- Voir lesquels de ces onglets sont ouverts

Quelques tâches courantes dans Coppice s’en servent :

- Ouvrir le site de staging et lire si le changement que vous venez de livrer est vraiment là.
- Lire un issue privé ou un document interne, puis rédiger le ticket ou le plan à partir de ce qui est écrit.
- Capturer une page où vous êtes connecté après un déploiement, pour que vous puissiez vérifier le changement.

Cliquer, saisir du texte, choisir dans un menu et appuyer sur une touche restent désactivés tant que vous ne les activez pas pour cet agent-là. Ces actions ne s’exécutent que dans le chat, et seulement sur les sites que vous indiquez pour cet agent. Un lancement de ticket peut ouvrir et lire une page. Il ne peut pas cliquer ni saisir.

Publier, envoyer, acheter, supprimer et envoyer un formulaire ne s’exécutent pas tant que vous ne les approuvez pas. L’agent demande dans le chat et attend.

Pendant qu’un agent utilise le navigateur, vous pouvez le reprendre et vous en servir vous-même. L’étape suivante de l’agent attend que vous lui rendiez le navigateur. Si vous ne le faites pas, cette étape s’arrête au bout de cinq minutes.

## Le mettre en place

1. Ouvrez **System**, puis **Browser**.
2. Saisissez l’adresse du site et connectez-vous, comme dans n’importe quel navigateur.
3. Quittez la page. La session reste.

La prochaine fois qu’un agent ouvre ce site, vous y êtes déjà connecté.

Pour laisser un agent cliquer et saisir, ouvrez cet agent et activez **Let this agent click and type**. Ajoutez le site. Les autres sites restent en lecture seule pour cet agent. Ajouter `example.com` couvre aussi ses sous-domaines, comme `www.example.com`.

## Ce qui reste privé

La session est stockée dans Coppice, pas dans Chrome, Safari ou Firefox. Elle reste après un redémarrage de Coppice. L’effacer ici ne vous déconnecte pas de votre propre navigateur, et vous déconnecter là-bas n’efface pas Coppice. Cela ne vous déconnecte pas non plus de Coppice lui-même.

Tout agent de l’application de bureau peut ouvrir et lire un site où vous vous êtes connecté. Seul un agent que vous avez autorisé peut cliquer ou saisir, et seulement sur les sites que vous avez indiqués pour lui. Ces clics ont lieu dans le chat, pas pendant un lancement de ticket.

Une seule action de navigateur s’exécute à la fois. L’adresse doit être une adresse web ordinaire, `http` ou `https`.

## Se déconnecter, et ce que les agents ne peuvent pas faire

Ouvrez **System → Settings**. Sous **Browser**, effacez un site, ou effacez tous les sites. Cela retire la session de Coppice. Votre propre navigateur n’est pas modifié.

Les agents ne peuvent pas :

- Utiliser les cookies de votre propre navigateur
- Cliquer ou saisir tant que vous ne l’avez pas activé pour eux, et ensuite seulement sur les sites que vous indiquez
- Publier, envoyer, acheter, supprimer ou envoyer un formulaire tant que vous ne l’avez pas approuvé
- Ouvrir un fichier de votre ordinateur comme s’il s’agissait d’une page web

La version courte est dans [Concepts](/docs/concepts#the-browser).
