package oidc

import (
	"context"
	"encoding/json"
	"net/http"
	"net/http/httptest"
	"testing"

	"github.com/stretchr/testify/assert"
	"github.com/stretchr/testify/require"
)

func envOf(vars map[string]string) Getenv {
	return func(key string) string { return vars[key] }
}

// fakeCoolify answers the token exchange: it accepts only acceptedIDToken.
func fakeCoolify(t *testing.T, acceptedIDToken string) *httptest.Server {
	t.Helper()
	server := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		assert.Equal(t, http.MethodPost, r.Method)
		assert.Equal(t, "/api/v1/auth/oidc/token", r.URL.Path)
		assert.Empty(t, r.Header.Get("Authorization"))
		var body struct {
			Token string `json:"token"`
		}
		require.NoError(t, json.NewDecoder(r.Body).Decode(&body))
		w.Header().Set("Content-Type", "application/json")
		if body.Token != acceptedIDToken {
			w.WriteHeader(http.StatusUnauthorized)
			_, _ = w.Write([]byte(`{"message":"No trusted publisher matches this token."}`))
			return
		}
		_, _ = w.Write([]byte(`{"access_token":"1|short-lived","token_type":"Bearer","expires_in":900}`))
	}))
	t.Cleanup(server.Close)
	return server
}

func TestAccessToken_GitHubActions_RequestsIDTokenForInstanceAudience(t *testing.T) {
	coolify := fakeCoolify(t, "github-jwt")
	github := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		assert.Equal(t, "/token", r.URL.Path)
		assert.Equal(t, "2", r.URL.Query().Get("api-version"))
		assert.Equal(t, coolify.URL, r.URL.Query().Get("audience"))
		assert.Equal(t, "bearer request-token", r.Header.Get("Authorization"))
		_, _ = w.Write([]byte(`{"value":"github-jwt"}`))
	}))
	defer github.Close()

	token, err := AccessToken(context.Background(), envOf(map[string]string{
		"GITHUB_ACTIONS":                 "true",
		"ACTIONS_ID_TOKEN_REQUEST_URL":   github.URL + "/token?api-version=2",
		"ACTIONS_ID_TOKEN_REQUEST_TOKEN": "request-token",
	}), coolify.URL+"/")

	require.NoError(t, err)
	assert.Equal(t, "1|short-lived", token)
}

func TestAccessToken_AudienceEnvOverridesInstanceURL(t *testing.T) {
	coolify := fakeCoolify(t, "github-jwt")
	github := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		assert.Equal(t, "my-audience", r.URL.Query().Get("audience"))
		_, _ = w.Write([]byte(`{"value":"github-jwt"}`))
	}))
	defer github.Close()

	_, err := AccessToken(context.Background(), envOf(map[string]string{
		"ACTIONS_ID_TOKEN_REQUEST_URL":   github.URL + "/token?api-version=2",
		"ACTIONS_ID_TOKEN_REQUEST_TOKEN": "request-token",
		"COOLIFY_OIDC_AUDIENCE":          "my-audience",
	}), coolify.URL)

	require.NoError(t, err)
}

func TestAccessToken_IDTokenEnv_IsExchanged(t *testing.T) {
	coolify := fakeCoolify(t, "gitlab-jwt")

	token, err := AccessToken(context.Background(), envOf(map[string]string{
		"COOLIFY_ID_TOKEN": "gitlab-jwt",
	}), coolify.URL)

	require.NoError(t, err)
	assert.Equal(t, "1|short-lived", token)
}

func TestAccessToken_RejectedIDToken_ShowsServerMessageAndHint(t *testing.T) {
	coolify := fakeCoolify(t, "other-jwt")

	_, err := AccessToken(context.Background(), envOf(map[string]string{
		"COOLIFY_ID_TOKEN": "gitlab-jwt",
	}), coolify.URL)

	require.Error(t, err)
	assert.Contains(t, err.Error(), "No trusted publisher matches this token.")
	assert.Contains(t, err.Error(), "Security → API Tokens → Trusted publishers")
	assert.Contains(t, err.Error(), "audience: "+coolify.URL)
	assert.NotContains(t, err.Error(), "gitlab-jwt")
}

func TestAccessToken_DoesNotFollowRedirects(t *testing.T) {
	other := httptest.NewServer(http.HandlerFunc(func(_ http.ResponseWriter, _ *http.Request) {
		t.Error("the ID token must not be sent to another host")
	}))
	defer other.Close()
	coolify := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		http.Redirect(w, r, other.URL+r.URL.Path, http.StatusTemporaryRedirect)
	}))
	defer coolify.Close()

	_, err := AccessToken(context.Background(), envOf(map[string]string{
		"COOLIFY_ID_TOKEN": "gitlab-jwt",
	}), coolify.URL)

	require.Error(t, err)
	assert.Contains(t, err.Error(), "HTTP 307")
}

func TestAccessToken_NoSource(t *testing.T) {
	_, err := AccessToken(context.Background(), envOf(nil), "https://coolify.example.com")

	assert.ErrorIs(t, err, ErrNoSource)
}

func TestAccessToken_GitHubActionsWithoutIDTokenPermission_HintsPermission(t *testing.T) {
	_, err := AccessToken(context.Background(), envOf(map[string]string{
		"GITHUB_ACTIONS": "true",
	}), "https://coolify.example.com")

	require.Error(t, err)
	assert.NotErrorIs(t, err, ErrNoSource)
	assert.Contains(t, err.Error(), "id-token: write")
}

func TestAudience(t *testing.T) {
	tests := []struct {
		instanceURL string
		want        string
	}{
		{"https://coolify.example.com", "https://coolify.example.com"},
		{"https://coolify.example.com/", "https://coolify.example.com"},
		{"http://10.0.0.5:8000/", "http://10.0.0.5:8000"},
		{"https://example.com/coolify", "https://example.com"},
	}
	for _, tt := range tests {
		t.Run(tt.instanceURL, func(t *testing.T) {
			got, err := Audience(envOf(nil), tt.instanceURL)
			require.NoError(t, err)
			assert.Equal(t, tt.want, got)
		})
	}
}
