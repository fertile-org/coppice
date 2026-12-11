---
title: Laisser les agents utiliser les sites où vous êtes connecté
metaTitle: "Sites où vos agents sont connectés"
description: "Demandez à un agent d’ouvrir un site. S’il doit se connecter, une carte apparaît. Ouvrez le navigateur, connectez-vous, puis Done. L’agent continue."
---

# Laisser les agents utiliser les sites où vous êtes connecté

Demandez à un agent de faire quelque chose sur un site : vérifier une page de staging, lire un issue privé, ou ouvrir un document que seule votre équipe peut voir. Coppice utilise son propre navigateur pour cela, pas celui que vous utilisez tous les jours.

Quand l’agent a besoin que vous vous connectiez, une carte de connexion apparaît dans le chat, ou sur le ticket. Sur le tableau, le ticket indique **Needs you · Sign in**.

1. Cliquez sur **Open browser**.
2. Connectez-vous sur ce site.
3. Cliquez sur **Done**.

L’agent continue à partir de là. Il peut ouvrir le site, lire la page et faire une capture.

<figure>
<img src="/assets/docs/sign-in-card.webp" width="1440" height="900" alt="Un chat qui demande d’ouvrir Gmail et de créer des tickets, avec une carte de connexion pour mail.google.com et les boutons Open browser, Done et Cancel.">
<figcaption>Ouvrez Gmail, connectez-vous, puis choisissez Done.</figcaption>
</figure>

**Cancel** arrête cette demande. L’agent ne continue pas à partir d’elle. Redemandez-lui quand vous voulez qu’il réessaie.

Une connexion expire au bout de 24 heures si vous ne l’avez pas terminée. Demandez à l’agent de redemander la connexion.

Vous pouvez aussi vous connecter à l’avance. Ouvrez **System → Browser**, connectez-vous et quittez la page. La prochaine fois qu’un agent ouvre ce site, la connexion est déjà là. Si l’agent a encore besoin de vous, utilisez la carte.

<figure>
<img src="/assets/docs/browser-sign-in.webp" width="1440" height="900" alt="La page Browser sous System, avec l’écran de connexion Google pour Gmail.">
<figcaption>La page de connexion Gmail, ouverte dans System → Browser.</figcaption>
</figure>

## Cliquer et saisir

Cliquer, saisir, choisir dans un menu et appuyer sur une touche restent bloqués tant que vous ne les activez pas pour cet agent. Ces actions ne s’exécutent que dans le chat, et seulement sur les sites que vous indiquez pour cet agent. Une exécution de ticket peut ouvrir et lire une page. Elle ne peut ni cliquer ni saisir.

Pour l’autoriser, ouvrez cet agent et activez **Let this agent click and type**. Ajoutez le site. Les autres sites restent en lecture seule pour cet agent. Ajouter `example.com` couvre aussi ses sous-domaines, comme `www.example.com`.

Publier, envoyer, acheter, supprimer et soumettre un formulaire ne s’exécutent pas tant que vous ne les approuvez pas. L’agent demande dans le chat et attend.

Pendant qu’un agent utilise le navigateur, vous pouvez le reprendre et l’utiliser vous-même. Son étape suivante attend que vous lui rendiez le navigateur. Sinon, cette étape s’arrête au bout de cinq minutes.

## Ce qui reste privé

La connexion est enregistrée dans Coppice, pas dans Chrome, Safari ou Firefox. Elle reste après un redémarrage de Coppice. L’effacer ici ne vous déconnecte pas de votre propre navigateur, et vous déconnecter là-bas n’efface pas Coppice. Cela ne vous déconnecte pas non plus de Coppice.

Tout agent de l’application de bureau peut ouvrir et lire un site auquel vous êtes connecté. Seul un agent que vous avez autorisé peut cliquer ou saisir, et seulement sur les sites que vous lui avez indiqués. Ces clics ont lieu dans le chat, pas pendant une exécution de ticket.

Une seule action de navigateur s’exécute à la fois. L’adresse doit être une adresse web ordinaire, `http` ou `https`.

## Se déconnecter

Ouvrez **System → Settings**. Sous **Browser**, effacez un site, ou tous les sites. Cela retire la connexion de Coppice. Votre propre navigateur reste tel quel.

Les agents ne peuvent pas utiliser les cookies de votre propre navigateur, ni ouvrir un fichier de votre ordinateur comme s’il s’agissait d’une page web.

La version courte est dans [Concepts](/docs/concepts#the-browser).
