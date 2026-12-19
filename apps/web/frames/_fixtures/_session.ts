// Who screens sign in as (Mirror's Signed in switch), unless a screen's fixtures give a
// session. Shaped like better-auth returns it: edit it to look like your users.

export default {
  user: { id: "user_1", name: "Ada Lovelace", email: "ada@example.com", emailVerified: true, image: null, createdAt: new Date("2026-01-12"), updatedAt: new Date("2026-01-12") },
  session: { id: "sess_1", userId: "user_1", token: "mirror", expiresAt: new Date("2099-01-01"), createdAt: new Date("2026-01-12"), updatedAt: new Date("2026-01-12") },
};
